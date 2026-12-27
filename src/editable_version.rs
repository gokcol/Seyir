//! A private, versioned edit document. The source before the last group and the
//! inserts live here, never in EXIF or the PNG/JPEG a user might share.
use super::*;
use crate::viewer::region_effect::{Mode, SavedEffect};
use image::RgbaImage;
use std::io::{self, Read, Write};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAGIC: &[u8; 8] = b"SEYAREA1";
const LIMIT: usize = 512 * 1024 * 1024;
const MAX_HEADER: usize = 16 * 1024 * 1024;
const BAD: &str = "Invalid editable version";

#[derive(serde::Serialize, serde::Deserialize)]
struct Plan {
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

pub(crate) fn write(mut file: impl Write, base: &RgbaImage, editor: &CropSelection) -> Result<()> {
    write_draft(&mut file, Some(base), editor)
}

// Recovery can share the verified original instead of writing all its pixels
// on every adjustment. Manually saved documents are always self contained.
pub(crate) fn write_draft(
    mut file: impl Write,
    base: Option<&RgbaImage>,
    editor: &CropSelection,
) -> Result<()> {
    let mut images = Vec::new();
    let mut plan = Plan {
        full: editor.areas.first().is_some_and(|a| a.full),
        looks: editor.areas.iter().map(|a| a.look).collect(),
        names: editor.areas.iter().map(|a| a.name.clone()).collect(),
        locked: editor.areas.iter().map(|a| a.locked).collect(),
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
    let header = serde_json::to_vec(&plan)?;
    if header.len() > MAX_HEADER || plan.areas.len() > 1024 {
        return Err(BAD.into());
    }
    file.write_all(MAGIC)?;
    let mut out = flate2::write::ZlibEncoder::new(file, flate2::Compression::fast());
    out.write_all(&(header.len() as u32).to_le_bytes())?;
    out.write_all(&header)?;
    let mut budget = LIMIT;
    for image in base.into_iter().chain(images.iter().map(|p| p.as_ref())) {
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

pub(crate) fn read_draft(
    mut file: impl Read,
    ctx: &egui::Context,
    original: Option<&RgbaImage>,
    areas: bool,
) -> Result<(Option<RgbaImage>, CropSelection)> {
    let mut signature = [0; 8];
    file.read_exact(&mut signature)?;
    if signature != *MAGIC {
        return Err(BAD.into());
    }
    let mut r = flate2::read::ZlibDecoder::new(file);
    let len = number(&mut r)? as usize;
    if len > MAX_HEADER {
        return Err(BAD.into());
    }
    let mut buf = vec![0; len];
    r.read_exact(&mut buf)?;
    let plan: Plan = serde_json::from_slice(&buf)?;
    let valid = |r: Rect| {
        r.is_positive()
            && Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
                .expand(0.0001)
                .contains_rect(r)
    };
    if plan.areas.len() > 1024
        || areas == plan.areas.is_empty()
        || plan.active >= plan.areas.len().max(1)
        || plan.trim.is_some_and(|r| !valid(r))
    {
        return Err(BAD.into());
    }
    let mut budget = LIMIT;
    let base = original
        .is_none()
        .then(|| bitmap(&mut r, &mut budget))
        .transpose()?;
    let pixels = original.or(base.as_ref()).ok_or(BAD)?;
    let mut editor = CropSelection::new(plan.angle);
    if !areas {
        if r.read(&mut [0; 1])? != 0 {
            return Err(BAD.into());
        }
        return Ok((base, editor));
    }
    let template = RegionEffect::new(ctx, pixels, plan.angle, Mode::Select)?;
    for (visible, rect, saved, has_image) in plan.areas {
        if !valid(rect) {
            return Err(BAD.into());
        }
        let img = has_image.then(|| bitmap(&mut r, &mut budget)).transpose()?;
        let effect = template.restore_effect(ctx, saved, img)?;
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
    if r.read(&mut [0; 1])? != 0 {
        return Err(BAD.into());
    }
    editor.active = plan.active;
    editor.prepare_composition(ctx, pixels);
    editor.photo_crop = plan.trim;
    editor.reveal = Some(plan.active);
    Ok((base, editor))
}

#[test]
fn editable_file_refuses_corrupt_or_oversized_data() {
    let ctx = egui::Context::default();
    assert!(read(&b"garbage!"[..], &ctx).is_err());
    let mut encoded = flate2::write::ZlibEncoder::new(MAGIC.to_vec(), flate2::Compression::fast());
    encoded.write_all(&u32::MAX.to_le_bytes()).unwrap();
    assert!(read(encoded.finish().unwrap().as_slice(), &ctx).is_err());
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
