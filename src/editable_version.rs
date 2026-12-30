//! Self-contained edit documents for saved versions and portable .seyir files.
//! The source and inserts stay out of the PNG/JPEG a user might share.
use super::*;
use crate::{
    metadata::Revision,
    output,
    viewer::region_effect::{Mode, SavedEffect},
};
use image::RgbaImage;
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
};
type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;
type Decoder<R> = flate2::bufread::ZlibDecoder<BufReader<R>>;
const MAGIC: &[u8; 8] = b"SEYAREA1";
// Refuse to flatten grouped edits silently in older versions of Seyir.
const LAYERED: &[u8; 8] = b"SEYAREA2";
// Older readers must never silently drop range masks or blend modes.
const ADVANCED: &[u8; 8] = b"SEYAREA3";
const SEQUENCE: &[u8; 8] = b"SEYAREA4";
const LIMIT: usize = 512 * 1024 * 1024;
const MAX_HEADER: usize = 16 * 1024 * 1024;
// Include dimensions and zlib overhead for incompressible bitmap data.
const MAX_PROJECT: u64 = (LIMIT + MAX_HEADER + 1024 * 1024) as u64;
const BAD: &str = "Invalid editable version";

pub(crate) fn project_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("seyir"))
}

fn signature(file: &mut impl Read) -> bool {
    let mut bytes = [0; 8];
    file.read_exact(&mut bytes).is_ok()
        && (bytes == *MAGIC || bytes == *LAYERED || bytes == *ADVANCED || bytes == *SEQUENCE)
}

// Collages share this extension but use ZIP. Route by the eight-byte signature
// without decompressing a project just to decide which editor should open it.
pub(crate) fn is_edit_project(path: &Path) -> bool {
    project_extension(path)
        && fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
        && File::open(path).is_ok_and(|mut file| signature(&mut file))
}

fn project_file(path: &Path) -> Result<File> {
    let target = fs::symlink_metadata(path)?;
    if !target.is_file() || target.len() > MAX_PROJECT {
        return Err(BAD.into());
    }
    let file = File::open(path)?;
    if Revision::from(&file.metadata()?) != Revision::from(&target) {
        return Err(BAD.into());
    }
    Ok(file)
}

// Apply only to the stored composition, before re-editing takes its baseline.
// Undo, recovery drafts and legacy .areas files retain their existing locks.
pub(crate) fn lock_project_areas(editor: &mut CropSelection) {
    for area in &mut editor.areas {
        area.locked = true;
    }
}

pub(crate) fn open_project(
    path: &Path,
    ctx: &egui::Context,
) -> Result<(RgbaImage, CropSelection), String> {
    if !project_extension(path) {
        return Err(tr("Choose a .seyir file.").into());
    }
    let (base, mut editor) = project_file(path)
        .and_then(|file| read(file, ctx))
        .map_err(|_| tr("Unable to open the edit project.").to_owned())?;
    // Older .seyir files could store unlocked selections.
    lock_project_areas(&mut editor);
    Ok((base, editor))
}

pub(crate) fn save_project(
    path: PathBuf,
    base: &RgbaImage,
    editor: &CropSelection,
    overwrite_confirmed: bool,
) -> Result<PathBuf, String> {
    if editor.active >= editor.areas.len() {
        return Err(tr("Unable to save the edit project.").into());
    }
    save_file(path, overwrite_confirmed, |file| {
        write_document(file, Some(base), editor, true)
    })
}

fn save_file(
    mut path: PathBuf,
    overwrite_confirmed: bool,
    write: impl FnOnce(&mut File) -> Result<()>,
) -> Result<PathBuf, String> {
    let inferred = path.extension().is_none();
    if inferred {
        path.set_extension("seyir");
    }
    if !project_extension(&path) {
        return Err(tr("Choose a .seyir file.").into());
    }
    let failed = tr("Unable to save the edit project.");
    let target = output::target_metadata(&path).map_err(|_| failed.to_owned())?;
    // Confirmation applies only to the exact path chosen. Never replace a
    // collage, unrelated file or malformed header, even after confirmation.
    if target.is_some()
        && (inferred || !overwrite_confirmed || project_file(&path).and_then(check_header).is_err())
    {
        return Err(tr("Choose a new filename.").into());
    }
    // Same-volume staging, sync, revision check and atomic persist. A new
    // destination stays no-clobber even if another app writes it meanwhile.
    output::write_file(&path, target, |file| {
        write(file).map_err(|_| failed.to_owned())
    })
    .map_err(|_| failed.to_owned())?;
    Ok(path)
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Plan {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    layers: Vec<(usize, std::sync::Arc<Layer>)>,
    #[serde(default)]
    full: bool,
    #[serde(default)]
    looks: Vec<Option<crate::viewer::light_color::Look>>,
    #[serde(default)]
    locked: Vec<bool>,
    #[serde(default)]
    names: Vec<String>,
    angle: f32,
    active: usize,
    trim: Option<Rect>,
    areas: Vec<(bool, Rect, SavedEffect, bool)>,
}

impl Plan {
    fn valid(&self, areas: bool) -> bool {
        let bounds = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)).expand(0.0001);
        let valid_rect = |r: Rect| r.is_positive() && bounds.contains_rect(r);
        let mut ids = std::collections::HashSet::new();
        let mut start = None;
        let layers_valid = self.layers.iter().all(|(index, layer)| {
            let valid = *index < self.areas.len()
                && start.map_or(*index == usize::from(self.full), |previous| {
                    *index > previous
                })
                && layer.id != 0
                && ids.insert(layer.id)
                && layer.opacity <= 100
                && layer.name.chars().count() <= 48
                && !layer.name.chars().any(char::is_control);
            start = Some(*index);
            valid
        });
        layers_valid
            && self.angle.is_finite()
            && self.areas.len() <= layers::MAX_TARGETS
            && areas != self.areas.is_empty()
            && self.active < self.areas.len().max(1)
            && self.trim.is_none_or(valid_rect)
            && self.areas.iter().all(|(_, rect, _, _)| valid_rect(*rect))
    }
}

#[cfg(test)]
pub(crate) fn write(mut file: impl Write, base: &RgbaImage, editor: &CropSelection) -> Result<()> {
    write_draft(&mut file, Some(base), editor)
}

// Recovery can share the verified original instead of writing all its pixels
// on every adjustment. Manually saved documents are always self contained.
pub(crate) fn write_draft(
    file: impl Write,
    base: Option<&RgbaImage>,
    editor: &CropSelection,
) -> Result<()> {
    write_document(file, base, editor, false)
}

fn write_document(
    mut file: impl Write,
    base: Option<&RgbaImage>,
    editor: &CropSelection,
    lock_positions: bool,
) -> Result<()> {
    let Snapshot { plan, images } = Snapshot::capture(editor, lock_positions);
    if !plan.valid(editor.is_area_editor()) {
        return Err(BAD.into());
    }
    let header = serde_json::to_vec(&plan)?;
    if header.len() > MAX_HEADER {
        return Err(BAD.into());
    }
    let advanced = editor
        .areas
        .iter()
        .any(|a| a.layer.blend != layers::BlendMode::Normal || a.effect.requires_48());
    file.write_all(if advanced {
        ADVANCED
    } else if plan.layers.is_empty() {
        MAGIC
    } else {
        LAYERED
    })?;
    let mut out = flate2::write::ZlibEncoder::new(file, flate2::Compression::fast());
    out.write_all(&(header.len() as u32).to_le_bytes())?;
    out.write_all(&header)?;
    write_images(
        out,
        base.into_iter().chain(images.iter().map(|p| p.as_ref())),
    )
}

fn write_images<'a, W: Write>(
    mut out: flate2::write::ZlibEncoder<W>,
    images: impl Iterator<Item = &'a RgbaImage>,
) -> Result<()> {
    let mut budget = LIMIT;
    for image in images {
        let (w, h) = image.dimensions();
        crate::decode::validate_dimensions(w, h)?;
        if image.as_raw().len() != w as usize * h as usize * 4 {
            return Err(BAD.into());
        }
        budget = budget
            .checked_sub(image.as_raw().len())
            .ok_or("Editable version is too large")?;
        out.write_all(&image.width().to_le_bytes())?;
        out.write_all(&image.height().to_le_bytes())?;
        out.write_all(image.as_raw())?;
    }
    out.finish()?;
    Ok(())
}
fn number(r: &mut impl Read) -> io::Result<u32> {
    let mut buf = [0; 4];
    r.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}
fn bitmap(r: &mut impl Read, budget: &mut usize) -> Result<RgbaImage> {
    let (w, h) = (number(r)?, number(r)?);
    crate::decode::validate_dimensions(w, h)?;
    let n = w as usize * h as usize * 4;
    *budget = budget.checked_sub(n).ok_or(BAD)?;
    let mut bytes = vec![0; n];
    r.read_exact(&mut bytes)?;
    RgbaImage::from_raw(w, h, bytes).ok_or(BAD.into())
}
pub(crate) fn read(file: impl Read, ctx: &egui::Context) -> Result<(RgbaImage, CropSelection)> {
    let (base, editor) = read_draft(file, ctx, None, true)?;
    Ok((base.ok_or(BAD)?, editor))
}

fn read_plan<R: Read>(mut file: R, areas: bool) -> Result<(Plan, Decoder<R>)> {
    let mut magic = [0; 8];
    file.read_exact(&mut magic)?;
    if magic != *MAGIC && magic != *LAYERED && magic != *ADVANCED {
        return Err(BAD.into());
    }
    let mut r = Decoder::new(BufReader::new(file));
    let len = number(&mut r)? as usize;
    if len > MAX_HEADER {
        return Err(BAD.into());
    }
    let mut buf = vec![0; len];
    r.read_exact(&mut buf)?;
    let plan: Plan = serde_json::from_slice(&buf)?;
    if !plan.valid(areas) || (magic != *ADVANCED && (magic == *LAYERED) == plan.layers.is_empty()) {
        return Err(BAD.into());
    }
    Ok((plan, r))
}

fn finish(mut r: Decoder<impl Read>) -> Result<()> {
    // Require a complete zlib stream, with no extra payload inside or after it.
    if r.read(&mut [0; 1])? != 0 || !r.into_inner().fill_buf()?.is_empty() {
        return Err(BAD.into());
    }
    Ok(())
}

pub(crate) fn read_draft(
    file: impl Read,
    ctx: &egui::Context,
    original: Option<&RgbaImage>,
    areas: bool,
) -> Result<(Option<RgbaImage>, CropSelection)> {
    let (plan, mut r) = read_plan(file, areas)?;
    let mut budget = LIMIT;
    let base = original
        .is_none()
        .then(|| bitmap(&mut r, &mut budget))
        .transpose()?;
    let pixels = original.or(base.as_ref()).ok_or(BAD)?;
    let mut editor = CropSelection::new(plan.angle);
    if !areas {
        finish(r)?;
        return Ok((base, editor));
    }
    let mut snapshot = Snapshot {
        plan,
        images: vec![],
    };
    snapshot.load_images(&mut r, &mut budget)?;
    finish(r)?;
    editor = snapshot.restore(ctx, pixels)?;
    Ok((base, editor))
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Snapshot {
    plan: Plan,
    #[serde(skip)]
    images: Vec<Arc<RgbaImage>>,
}
impl Snapshot {
    pub(crate) fn capture(editor: &CropSelection, lock_positions: bool) -> Self {
        let mut images = Vec::new();
        let mut plan = Plan {
            layers: if editor.custom_layers() {
                editor
                    .layer_starts()
                    .map(|i| (i, editor.areas[i].layer.clone()))
                    .collect()
            } else {
                Vec::new()
            },
            full: editor.areas.first().is_some_and(|a| a.full),
            looks: editor.areas.iter().map(|a| a.look).collect(),
            names: editor.areas.iter().map(|a| a.name.clone()).collect(),
            locked: editor
                .areas
                .iter()
                .map(|a| lock_positions || a.locked)
                .collect(),
            angle: editor.angle(),
            active: editor.active,
            trim: editor.photo_crop,
            areas: vec![],
        };
        for a in &editor.areas {
            let (effect, insert) = a.effect.save_effect();
            plan.areas
                .push((a.visible, a.rect, effect, insert.is_some()));
            if let Some(img) = insert {
                images.push(img);
            }
        }

        Self { plan, images }
    }
    pub(crate) fn valid(&self) -> bool {
        self.plan.valid(true)
    }
    pub(crate) fn bytes(&self) -> usize {
        self.images.iter().map(|im| im.as_raw().len()).sum()
    }
    fn load_images(&mut self, r: &mut impl Read, budget: &mut usize) -> Result<()> {
        for (_, _, _, present) in &self.plan.areas {
            if *present {
                self.images.push(Arc::new(bitmap(r, budget)?));
            }
        }
        Ok(())
    }
    pub(crate) fn restore(&self, ctx: &egui::Context, pixels: &RgbaImage) -> Result<CropSelection> {
        let plan = self.plan.clone();
        let mut editor = CropSelection::new(plan.angle);
        let mut images = self.images.iter();
        let template = RegionEffect::new(ctx, pixels, plan.angle, Mode::Select)?;
        let mut layers = plan.layers.into_iter().peekable();
        let mut current = std::sync::Arc::<Layer>::default();
        for (visible, rect, saved, has_image) in plan.areas {
            if let Some((_, group)) = layers.next_if(|(idx, _)| *idx == editor.areas.len()) {
                current = group;
            }
            let img = has_image
                .then(|| images.next().map(|p| p.as_ref().clone()).ok_or(BAD))
                .transpose()?;
            let mut effect = template.restore_effect(ctx, saved, img)?;
            // Build 99 stored confined strokes in image coordinates only.
            effect.bind_healing(rect);
            let full = plan.full && editor.areas.is_empty();
            if full
                && (rect != Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
                    || effect.shape != crate::viewer::region_effect::Shape::Rectangle
                    || effect.rotation != 0.
                    || effect.mode().insert()
                    || effect.feather != 0
                    || !effect.mask.empty())
            {
                return Err(BAD.into());
            }
            editor.areas.push(Area {
                layer: if full { Layer::base() } else { current.clone() },
                full,
                look: plan
                    .looks
                    .get(editor.areas.len())
                    .copied()
                    .flatten()
                    .filter(|l| l.matches(effect.color())),
                name: plan
                    .names
                    .get(editor.areas.len())
                    .map(|s| s.chars().take(48).collect())
                    .unwrap_or_default(),
                locked: full
                    || plan
                        .locked
                        .get(editor.areas.len())
                        .copied()
                        .unwrap_or(false),
                rect,
                visible,
                effect,
            });
        }

        editor.active = plan.active;
        editor.prepare_composition(ctx, pixels);
        editor.photo_crop = plan.trim;
        editor.reveal = Some(plan.active);
        Ok(editor)
    }
}

// The fourth format stores one source bitmap followed only by inserted art.
// Earlier versions reject its signature instead of flattening away later steps.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum Step {
    Transform(Arc<crate::viewer::ProjectOperation>),
    Adjust(Arc<Snapshot>),
}
impl Step {
    pub(crate) fn transform(op: crate::viewer::ProjectOperation) -> Self {
        Self::Transform(Arc::new(op))
    }
    pub(crate) fn operation(&self) -> Option<&crate::viewer::ProjectOperation> {
        if let Step::Transform(op) = self {
            Some(op.as_ref())
        } else {
            None
        }
    }
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Adjust(snapshot) => snapshot.valid(),
            Self::Transform(operation) => operation.valid(),
        }
    }
}
fn check_header(mut file: File) -> Result<()> {
    use std::io::Seek;
    let mut magic = [0; 8];
    file.read_exact(&mut magic)?;
    if magic == *SEQUENCE {
        read_sequence_header(file)?;
    } else {
        file.rewind()?;
        read_plan(file, true)?;
    }
    Ok(())
}

fn read_sequence_header(file: File) -> Result<(Vec<Step>, Decoder<File>)> {
    let mut input = Decoder::new(BufReader::new(file));
    let size = number(&mut input)? as usize;
    if size > MAX_HEADER {
        return Err(BAD.into());
    }
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes)?;
    let steps: Vec<Step> = serde_json::from_slice(&bytes)?;
    if steps.len() > 256 || !steps.iter().all(Step::valid) {
        return Err(BAD.into());
    }
    Ok((steps, input))
}

pub(crate) fn read_sequence(path: &Path) -> Result<Option<(RgbaImage, Vec<Step>)>> {
    let mut file = project_file(path)?;
    let mut magic = [0; 8];
    file.read_exact(&mut magic)?;
    if magic != *SEQUENCE {
        return Ok(None);
    }
    let (mut steps, mut input) = read_sequence_header(file)?;
    let mut budget = LIMIT;
    let source = bitmap(&mut input, &mut budget)?;
    for step in &mut steps {
        if let Step::Adjust(snapshot) = step {
            Arc::get_mut(snapshot)
                .ok_or(BAD)?
                .load_images(&mut input, &mut budget)?;
        }
    }
    finish(input)?;
    Ok(Some((source, steps)))
}

pub(crate) fn save_sequence(
    path: PathBuf,
    base: &RgbaImage,
    steps: &[Step],
    replace: bool,
) -> Result<PathBuf, String> {
    save_file(path, replace, |file| {
        if steps.len() > 256 || !steps.iter().all(Step::valid) {
            return Err(BAD.into());
        }
        let header = serde_json::to_vec(steps)?;
        if header.len() > MAX_HEADER {
            return Err(BAD.into());
        }
        file.write_all(SEQUENCE)?;
        let mut out = flate2::write::ZlibEncoder::new(file, flate2::Compression::fast());
        out.write_all(&(header.len() as u32).to_le_bytes())?;
        out.write_all(&header)?;
        let inserts = steps
            .iter()
            .filter_map(|step| match step {
                Step::Adjust(s) => Some(s.images.iter().map(AsRef::as_ref)),
                _ => None,
            })
            .flatten();
        write_images(out, std::iter::once(base).chain(inserts))
    })
}

#[test]
fn editable_file_refuses_corrupt_or_oversized_data() {
    let ctx = egui::Context::default();
    assert!(read(&b"garbage!"[..], &ctx).is_err());
    let mut encoded = flate2::write::ZlibEncoder::new(MAGIC.to_vec(), flate2::Compression::fast());
    encoded.write_all(&u32::MAX.to_le_bytes()).unwrap();
    assert!(read(encoded.finish().unwrap().as_slice(), &ctx).is_err());
}

#[cfg(test)]
fn project_sample(ctx: &egui::Context) -> (RgbaImage, CropSelection) {
    let base = RgbaImage::from_pixel(80, 64, image::Rgba([135, 20, 15, 210]));
    let mut editor = CropSelection::new(0.);
    editor.set_effect(RegionEffect::new(ctx, &base, 0., Mode::Replace).unwrap());
    editor.start_full(false);
    editor.areas[0].effect.pick(ctx, [135, 20, 15]);
    editor.paste(
        ctx,
        Ok(RgbaImage::from_pixel(8, 8, image::Rgba([10, 140, 50, 170]))),
    );
    editor.areas[1].name = "Badge".into();
    (base, editor)
}

#[test]
fn blended_repeated_adjustments_match_preview_apply_and_reopened_projects() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let (base, mut editor) = project_sample(&ctx);
    editor.areas[0].effect.add_step(&ctx, Mode::Invert);
    editor.areas[0].effect.add_step(&ctx, Mode::Duotone);
    editor.areas[0].effect.add_step(&ctx, Mode::Invert);
    editor.layer_command(1, LayerCommand::Blend(layers::BlendMode::Screen));
    let expected = editor.apply_areas(base.clone());
    assert_ne!(expected, base);
    assert_eq!(editor.render_areas(base.clone(), true), expected);
    let path = save_project(dir.path().join("Creative"), &base, &editor, false).unwrap();
    assert!(fs::read(&path).unwrap().starts_with(ADVANCED));
    assert!(is_edit_project(&path));
    let (original, mut edit) = open_project(&path, &egui::Context::default()).unwrap();
    assert_eq!(base, original);
    assert_eq!(edit.areas[0].effect.inventory().count(), 4);
    assert_eq!(edit.areas[1].layer.blend, layers::BlendMode::Screen);
    assert_eq!(edit.apply_areas(original.clone()), expected);
    assert!(edit.areas[0].effect.delete_inventory_step(&ctx, 1));
    assert_ne!(edit.apply_areas(original), expected);
}

#[test]
fn layered_projects_reject_ambiguous_groups_and_invalid_properties() {
    use std::sync::Arc;
    let (base, mut editor) = project_sample(&egui::Context::default());
    editor.layer_command(1, LayerCommand::New);
    let mut file = vec![];
    write(&mut file, &base, &editor).unwrap();
    let (mut plan, _) = read_plan(file.as_slice(), true).unwrap();
    assert_eq!(plan.layers.len(), 2);
    let original = plan.layers.clone();
    let (first, second) = (original[0].0, original[1].0);
    assert_eq!((first, second), (1, 2));
    for (i, start) in [(0, 0), (0, second), (1, first), (1, plan.areas.len())] {
        plan.layers.clone_from(&original);
        plan.layers[i].0 = start;
        assert!(!plan.valid(true));
    }
    plan.layers.clone_from(&original);
    let layer = &original[1].1;
    for bad in [
        Layer {
            id: 0,
            ..(**layer).clone()
        },
        Layer {
            id: original[0].1.id,
            ..(**layer).clone()
        },
        Layer {
            opacity: 101,
            ..(**layer).clone()
        },
        Layer {
            name: "a\nb".into(),
            ..(**layer).clone()
        },
        Layer {
            name: "a".repeat(49),
            ..(**layer).clone()
        },
    ] {
        plan.layers[1].1 = Arc::new(bad);
        assert!(!plan.valid(true));
    }
    file[..8].copy_from_slice(MAGIC);
    assert!(read_plan(file.as_slice(), true).is_err());
}

#[test]
fn healing_uses_the_rotated_selection_in_preview_apply_and_reopened_projects() {
    use crate::viewer::region_effect::Shape;
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let background = image::Rgba([90, 130, 160, 255]);
    let defect = image::Rgba([0, 0, 0, 255]);
    let mut base = RgbaImage::from_pixel(200, 200, background);
    // Each dab straddles the boundary. The last pair tests the curved edge
    // inside the rotated bounding box, away from the original rectangle.
    for p in [(71, 100), (69, 100), (81, 56), (78, 55)] {
        base[p] = defect;
    }
    let mut editor = CropSelection::new(0.);
    editor.set_effect(RegionEffect::new(&ctx, &base, 0., Mode::Select).unwrap());
    let area = &mut editor.areas[0];
    let rect = Rect::from_min_max(pos2(0.2, 0.35), pos2(0.8, 0.65));
    area.rect = rect;
    area.effect.shape = Shape::Ellipse;
    area.effect.rotation = 90.;
    area.effect.choose_tool(&ctx, Mode::Heal, false);
    for (x, y) in [(71., 100.), (81., 56.)] {
        area.effect.stroke(pos2(x / 200., y / 200.), true);
    }
    let mut expected = base.clone();
    expected[(71, 100)] = background;
    expected[(81, 56)] = background;
    assert_eq!(editor.render_areas(base.clone(), true), expected);
    assert_eq!(editor.apply_areas(base.clone()), expected);
    let path = save_project(dir.path().join("Heal"), &base, &editor, false).unwrap();
    let (original, reopened) = open_project(&path, &egui::Context::default()).unwrap();
    let area = &reopened.areas[0];
    assert!(area.locked && area.has_selection());
    assert_eq!(area.fitted([200, 200]), rect);
    assert!(area.contains([200, 200], pos2(0.405, 0.28)));
    assert!(!area.contains([200, 200], pos2(0.39, 0.275)));
    assert_eq!(reopened.apply_areas(original), expected);
}

#[test]
fn healing_moves_with_the_area_across_saves_including_build_99_strokes() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let bg = image::Rgba([120, 135, 150, 255]);
    let spot = image::Rgba([0, 0, 0, 255]);
    let mut base = RgbaImage::from_pixel(200, 200, bg);
    for x in [50, 100, 120, 150, 170] {
        base[(x, 100)] = spot;
    }
    let mut editor = CropSelection::new(0.);
    editor.set_effect(RegionEffect::new(&ctx, &base, 0., Mode::Select).unwrap());
    let a = &mut editor.areas[0];
    a.rect = Rect::from_center_size(pos2(0.25, 0.5), vec2(0.4, 0.4));
    a.effect.choose_tool(&ctx, Mode::Heal, false);
    // Build 99 has no recorded frame.
    a.effect.stroke(pos2(0.25, 0.5), true);
    let path = save_project(dir.path().join("Moved"), &base, &editor, false).unwrap();
    let (_, mut edit) = open_project(&path, &ctx).unwrap();
    let a = &mut edit.areas[0];
    a.locked = false;
    a.rect = a.rect.translate(vec2(0.25, 0.));
    a.effect.stroke_at(pos2(0.6, 0.5), true, a.rect);
    let mut expected = base.clone();
    expected[(100, 100)] = bg;
    expected[(120, 100)] = bg;
    assert_eq!(edit.apply_areas(base.clone()), expected);
    save_project(path.clone(), &base, &edit, true).unwrap();
    let (_, mut restored) = open_project(&path, &ctx).unwrap();
    assert_eq!(restored.apply_areas(base.clone()), expected);
    let a = &mut restored.areas[0];
    a.locked = false;
    a.rect = a.rect.translate(vec2(0.25, 0.));
    let mut expected = base.clone();
    expected[(150, 100)] = bg;
    expected[(170, 100)] = bg;
    assert_eq!(restored.apply_areas(base), expected);
}

#[test]
fn portable_project_keeps_original_replacement_and_insert_across_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let (path, expected, applied) = {
        let ctx = egui::Context::default();
        let (base, editor) = project_sample(&ctx);
        let path = save_project(dir.path().join("My edit"), &base, &editor, false).unwrap();
        let result = editor.apply_areas(base.clone());
        (path, base, result)
    };
    assert_eq!(path, dir.path().join("My edit.seyir"));
    assert!(is_edit_project(&path));
    let ctx = egui::Context::default();
    let (base, mut editor) = open_project(&path, &ctx).unwrap();
    assert_eq!(base, expected);
    assert_eq!(editor.active, 1);
    assert_eq!(editor.areas[1].name, "Badge");
    assert_eq!(editor.apply_areas(base.clone()), applied);
    assert_ne!(applied[(0, 0)], base[(0, 0)]);
    assert_ne!(applied[(40, 32)], applied[(0, 0)]);
    editor.areas[1].visible = false;
    editor.areas[0].effect.reset_tool(&ctx);
    assert_eq!(editor.apply_areas(base.clone()), base);
    save_project(path.clone(), &base, &editor, true).unwrap();
    let (_, updated) = open_project(&path, &ctx).unwrap();
    assert!(!updated.areas[1].visible);
    assert_eq!(updated.apply_areas(base.clone()), base);
    let private = path.with_extension("areas");
    fs::rename(path, &private).unwrap();
    assert!(!is_edit_project(&private));
    assert!(open_project(&private, &ctx).is_err());
    assert_eq!(read(File::open(private).unwrap(), &ctx).unwrap().0, base);
}

#[test]
fn repeated_project_edits_reopen_with_the_original_and_exact_result() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let (original, editor) = project_sample(&ctx);
    let path = save_project(
        dir.path().join("roundtrip.seyir"),
        &original,
        &editor,
        false,
    )
    .unwrap();
    let mut expected = editor.apply_areas(original.clone());
    for step in 0..24 {
        let ctx = egui::Context::default();
        let (base, mut edit) = open_project(&path, &ctx).unwrap();
        assert_eq!(base, original);
        assert_eq!(edit.apply_areas(base.clone()), expected);
        assert_eq!(edit.areas.len(), 2);
        assert!(edit.areas[1].locked);
        if step > 0 {
            assert_eq!(edit.areas[1].name, format!("Badge {step}"));
        }
        edit.areas[1].name = format!("Badge {}", step + 1);
        edit.areas[1].visible = !edit.areas[1].visible;
        let next = edit.apply_areas(base.clone());
        assert_ne!(next, expected);
        expected = next;
        save_project(path.clone(), &base, &edit, true).unwrap();
    }
    let (base, edit) = open_project(&path, &ctx).unwrap();
    assert_eq!(edit.areas[1].name, "Badge 24");
    assert_eq!(edit.apply_areas(base), expected);
}

#[test]
fn project_locks_geometry_on_disk_and_on_open_without_changing_private_versions() {
    use crate::viewer::region_effect::Shape;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Detail.seyir");
    let ctx = egui::Context::default();
    let (base, mut editor) = project_sample(&ctx);
    editor.add_area(false);
    let local = &mut editor.areas[2];
    let rect = Rect::from_min_max(pos2(0.137, 0.25), pos2(0.75, 0.823));
    local.rect = rect;
    local.effect.shape = Shape::Ellipse;
    local.effect.rotation = 17.25;
    local.effect.quick_tool(&ctx, Mode::Pixelate);
    editor.prepare_composition(&ctx, &base);
    let rendered = editor.apply_areas(base.clone());
    // A pre-lock project stored the same bytes as a private editable version.
    write(File::create(&path).unwrap(), &base, &editor).unwrap();
    let (_, private) = read(File::open(&path).unwrap(), &ctx).unwrap();
    assert!(private.areas[0].locked);
    assert!(private.areas[1..].iter().all(|a| !a.locked));

    let (_, mut previous) = open_project(&path, &ctx).unwrap();
    assert!(previous.areas.iter().all(|a| a.locked));
    previous.reopen_adjustments();
    previous.start_selection(SelectionMode::New, Tool::Polygon);
    assert!(previous.drawing.is_none());
    assert_eq!(previous.changed_since_apply(), Some(false));
    previous.toggle_lock(2);
    previous.start_selection(SelectionMode::New, Tool::Polygon);
    assert!(previous.drawing.is_some());

    save_project(path.clone(), &base, &editor, true).unwrap();
    let (_, saved) = read(File::open(path).unwrap(), &ctx).unwrap();
    assert!(saved.areas.iter().all(|a| a.locked));
    assert_eq!(saved.areas[2].rect, rect);
    assert!(saved.areas[2].effect.shape == Shape::Ellipse);
    assert_eq!(saved.areas[2].effect.rotation, 17.25);
    assert_eq!(saved.apply_areas(base), rendered);
}

#[test]
fn deleting_the_final_project_adjustment_can_be_applied_saved_and_reopened() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let base = RgbaImage::from_pixel(64, 48, image::Rgba([130, 35, 22, 255]));
    for full in [false, true] {
        let path = dir.path().join(format!("Photo-{full}.seyir"));
        let mut editor = CropSelection::new(0.);
        editor.set_effect(RegionEffect::new(&ctx, &base, 0., Mode::Mono).unwrap());
        if full {
            editor.start_full(false);
        }
        save_project(path.clone(), &base, &editor, false).unwrap();
        let (_, mut reopened) = open_project(&path, &ctx).unwrap();
        reopened.reopen_adjustments();
        assert!(reopened.areas[0].effect.delete_inventory_step(&ctx, 0));
        assert!(matches!(
            reopened.pending_crop([64, 48]),
            (true, Some(CropAction::Apply { .. }))
        ));
        save_project(path.clone(), &base, &reopened, true).unwrap();
        let (_, mut cleared) = open_project(&path, &ctx).unwrap();
        cleared.reopen_adjustments();
        assert_eq!(cleared.pending_crop([64, 48]), (false, None));
        assert_eq!(cleared.full_image(), full);
        assert_eq!(cleared.areas[0].rect, editor.areas[0].rect);
        assert!(cleared.areas[0].locked && cleared.areas[0].effect.inventory().next().is_none());
        assert_eq!(cleared.apply_areas(base.clone()), base);
    }
}

#[test]
fn project_saves_protect_unconfirmed_foreign_and_linked_destinations() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let (base, editor) = project_sample(&ctx);
    let path = dir.path().join("new.seyir");
    save_project(path.clone(), &base, &editor, false).unwrap();
    let original = fs::read(&path).unwrap();
    assert!(save_project(path.clone(), &base, &editor, false).is_err());
    assert!(save_project(path.with_extension(""), &base, &editor, true).is_err());
    // A validation failure after staging must leave the previous file intact.
    assert!(save_project(path.clone(), &RgbaImage::new(32769, 1), &editor, true).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let other = dir.path().join("other.SEYIR");
    for bytes in [
        b"PK\x03\x04collage".as_slice(),
        b"notes",
        b"SEYAREA1not a plan",
    ] {
        fs::write(&other, bytes).unwrap();
        assert_eq!(is_edit_project(&other), bytes.starts_with(MAGIC));
        assert!(open_project(&other, &ctx).is_err());
        assert!(save_project(other.clone(), &base, &editor, true).is_err());
        assert_eq!(fs::read(&other).unwrap(), bytes);
    }
    let folder = path.with_file_name("folder.seyir");
    fs::create_dir(&folder).unwrap();
    assert!(save_project(folder, &base, &editor, true).is_err());
    assert!(save_project(path.with_extension("png"), &base, &editor, true).is_err());
    #[cfg(unix)]
    {
        let linked = path.with_file_name("link.seyir");
        std::os::unix::fs::symlink(&path, &linked).unwrap();
        assert!(!is_edit_project(&linked));
        assert!(open_project(&linked, &ctx).is_err());
        assert!(save_project(linked.clone(), &base, &editor, true).is_err());
        assert!(linked.is_symlink());
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn project_open_rejects_truncation_trailing_bytes_and_oversized_images() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let (base, editor) = project_sample(&ctx);
    let path = save_project(dir.path().join("Test.SEYIR"), &base, &editor, false).unwrap();
    assert!(is_edit_project(&path));
    let good = fs::read(&path).unwrap();
    let mut extra = good.clone();
    extra.push(0);
    let mut corrupt = good.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    for bytes in [&good[..good.len() - 1], &extra, &corrupt] {
        fs::write(&path, bytes).unwrap();
        assert!(open_project(&path, &ctx).is_err());
    }
    let (plan, _) = read_plan(&good[..], true).unwrap();
    let header = serde_json::to_vec(&plan).unwrap();
    let mut packed = flate2::write::ZlibEncoder::new(MAGIC.to_vec(), flate2::Compression::fast());
    packed
        .write_all(&(header.len() as u32).to_le_bytes())
        .unwrap();
    packed.write_all(&header).unwrap();
    packed.write_all(&u32::MAX.to_le_bytes()).unwrap();
    packed.write_all(&u32::MAX.to_le_bytes()).unwrap();
    fs::write(&path, packed.finish().unwrap()).unwrap();
    assert!(open_project(&path, &ctx).is_err());
}

#[test]
fn rotated_edit_document_preserves_overlap_order_hidden_areas_and_crop() {
    use crate::viewer::region_effect::Shape;
    let ctx = egui::Context::default();
    let image = RgbaImage::from_fn(90, 70, |x, y| {
        image::Rgba([(x * y) as u8, (x + 2 * y) as u8, 120, 255])
    });
    let mut editor = CropSelection::new(90.);
    let template = RegionEffect::new(&ctx, &image, 90., Mode::Select).unwrap();
    for i in 0..24 {
        let mut effect = template.fresh();
        effect.quick_tool(&ctx, [Mode::Pixelate, Mode::Fill, Mode::Mono][i % 3]);
        effect.shape = Shape::Ellipse;
        effect.feather = (i * 3) as u8;
        if i % 2 == 0 {
            effect.mask.gradient = Some(i as i16 * 6);
            effect.mask.dab(pos2(0.42, 0.6), 20);
        }
        effect.rotation = i as f32 * 7.5;
        editor.areas.push(Area {
            layer: Default::default(),
            full: false,
            look: None,
            rect: Rect::from_center_size(
                pos2(0.3 + (i % 6) as f32 * 0.08, 0.32 + (i / 6) as f32 * 0.12),
                vec2(0.43, 0.25),
            ),
            name: format!("Test {i}"),
            locked: i % 2 == 0,
            visible: i % 5 != 0,
            effect,
        });
    }
    editor.active = 12;
    editor.photo_crop = Some(Rect::from_min_max(pos2(0.1, 0.15), pos2(0.91, 0.8)));
    editor.prepare_composition(&ctx, &image);
    let mut bytes = Vec::new();
    write(&mut bytes, &image, &editor).unwrap();
    let (base, restored) = read(&bytes[..], &ctx).unwrap();
    assert_eq!(restored.areas[12].name, "Test 12");
    assert!(
        editor
            .areas
            .iter()
            .zip(&restored.areas)
            .all(|(a, b)| a.locked == b.locked && a.effect.mask == b.effect.mask)
    );
    assert_eq!(image, base);
    assert_eq!(restored.active, editor.active);
    assert_eq!(restored.areas.len(), 24);
    assert!(!restored.areas[5].visible);
    assert_eq!(restored.angle(), 90.);
    let oriented = canvas::oriented_pixels(&base, 90.).unwrap();
    let result = editor.apply_areas(oriented.clone());
    assert_ne!(result.dimensions(), oriented.dimensions());
    assert_eq!(restored.apply_areas(oriented), result);
}

#[test]
fn visibility_is_independent_for_groups_and_steps_even_when_everything_is_hidden() {
    let ctx = egui::Context::default();
    let (base, mut edit) = project_sample(&ctx);
    let expected = edit.apply_areas(base.clone());
    edit.begin_history();
    edit.revisit_inventory(&ctx, InventoryAction::Visibility(0, Some(0)));
    assert!(edit.areas[0].effect.step_hidden(0));
    edit.step_area(&ctx, false);
    assert_eq!(edit.apply_areas(base.clone()), expected);
    edit.step_area(&ctx, true);
    edit.revisit_inventory(&ctx, InventoryAction::Visibility(1, None));
    assert!(edit.has_adjustments());
    assert_eq!(edit.apply_areas(base.clone()), base);
    let tmp = tempfile::tempdir().unwrap();
    let path = save_project(tmp.path().join("Hidden.seyir"), &base, &edit, false).unwrap();
    let (base, mut again) = open_project(&path, &ctx).unwrap();
    assert!(
        again.areas[0].visible && !again.areas[1].visible && again.areas[0].effect.step_hidden(0)
    );
    assert_eq!(again.apply_areas(base.clone()), base);
    again.revisit_inventory(&ctx, InventoryAction::Visibility(1, None));
    again.revisit_inventory(&ctx, InventoryAction::Visibility(0, Some(0)));
    assert_eq!(again.apply_areas(base.clone()), expected);
    again.revisit_inventory(&ctx, InventoryAction::Visibility(1, Some(0)));
    let mut file = Vec::new();
    write(&mut file, &base, &again).unwrap();
    let (_, last) = read(file.as_slice(), &ctx).unwrap();
    assert!(last.areas[1].effect.step_hidden(0));
}
