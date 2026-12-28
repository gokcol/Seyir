//! Local patch healing. Strokes use image-relative coordinates and are replayed at export resolution.
use super::Placement;
use eframe::egui::{Pos2, Rect, Vec2, vec2};
use image::RgbaImage;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Stroke {
    // Keep the original points immutable. Each stroke can have been painted
    // at a different placement, including after moving an existing area.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    frame: Option<(Rect, f32)>,
    // None is legacy healing, false lightens, true darkens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    burn: Option<bool>,
    radius: f32,
    points: Vec<Pos2>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Brush {
    pub size: i32,
    // Earlier projects stored image-relative strokes without a selection mask.
    #[serde(default)]
    pub confined: bool,
    strokes: Vec<Stroke>,
    pub dirty: bool,
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            size: 24,
            confined: false,
            strokes: Vec::new(),
            dirty: false,
        }
    }
}

impl Brush {
    pub(super) fn valid(&self) -> bool {
        (3..=100).contains(&self.size)
            && self.strokes.iter().all(|s| {
                s.frame.is_none_or(|(rect, angle)| {
                    self.confined
                        && rect.is_positive()
                        && rect.is_finite()
                        && Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)).contains_rect(rect)
                        && angle.is_finite()
                }) && (0.001..=0.11).contains(&s.radius)
                    && s.points.iter().all(|p| {
                        p.is_finite() && (0.0..=1.).contains(&p.x) && (0.0..=1.).contains(&p.y)
                    })
            })
    }
    pub fn same_edit(&self, other: &Self) -> bool {
        self.size == other.size && self.confined == other.confined && self.strokes == other.strokes
    }

    pub fn active(&self) -> bool {
        !self.strokes.is_empty()
    }
    pub fn undo(&mut self) {
        self.strokes.pop();
        self.dirty = true;
    }
    pub fn radius(&self) -> f32 {
        self.size as f32 / 1000.
    }
    pub(super) fn bind_existing(&mut self, rect: Rect, rotation: f32) {
        if self.confined {
            for stroke in &mut self.strokes {
                stroke.frame.get_or_insert((rect, rotation));
            }
        }
    }

    pub fn dab(&mut self, pos: Pos2, start: bool, frame: Option<(Rect, f32)>, burn: Option<bool>) {
        if start || self.strokes.is_empty() {
            self.strokes.push(Stroke {
                frame,
                burn,
                radius: self.radius(),
                points: Vec::new(),
            });
        }
        let points = &mut self.strokes.last_mut().unwrap().points;
        if points.last() != Some(&pos) {
            points.push(pos);
            self.dirty = true;
        }
    }

    pub(super) fn consistent(&self, light: bool) -> bool {
        self.strokes.iter().all(|s| s.burn.is_some() == light)
    }

    pub fn apply(&self, pixels: &mut RgbaImage) {
        self.paint(pixels, None, |_, _| 255, 50);
    }

    pub(super) fn paint(
        &self,
        pixels: &mut RgbaImage,
        target: Option<&Placement>,
        coverage: impl Fn(u32, u32) -> u8,
        strength: i32,
    ) {
        let size = [pixels.width(), pixels.height()];
        let dims = vec2(pixels.width() as f32, pixels.height() as f32);
        let mut brush = Vec::new();
        for stroke in &self.strokes {
            let mut bounds = [size[0], size[1], 0, 0];
            let original = stroke.frame.and_then(|(rect, angle)| {
                let crate::crop::CropAction::Apply {
                    x,
                    y,
                    width,
                    height,
                } = crate::crop::pixel_bounds(rect, size)?
                else {
                    return None;
                };
                Some(Placement::new([x, y, width, height], angle, size))
            });
            let moved = target.zip(original.as_ref()).filter(|(a, b)| a != b);
            let radius = (stroke.radius * dims.min_elem()).max(1.);
            let mut prev: Option<Vec2> = None;
            for p in &stroke.points {
                let mut to = (p.to_vec2() * dims).min(dims - Vec2::splat(1.));
                if let Some((new, old)) = moved {
                    // Bound interpolation work even when a tiny area is enlarged.
                    // Keep off-canvas dabs outside, away from the edge pixels.
                    to = new.map_from(old, to).clamp(-dims, dims * 2.);
                }
                let from = prev.unwrap_or(to);
                let n = ((to - from).length() / (radius * 0.6)).ceil().max(1.) as usize;
                for i in 1..=n {
                    let center = from + (to - from) * (i as f32 / n as f32);
                    if stroke.burn.is_some() {
                        // One continuous stroke has one exposure, independent of event frequency.
                        if brush.is_empty() {
                            brush.resize(pixels.len() / 4, 0u8);
                        }
                        let lo = (center - Vec2::splat(radius)).floor().max(Vec2::ZERO);
                        let hi = (center + Vec2::splat(radius + 1.)).ceil().min(dims);
                        bounds[0] = bounds[0].min(lo.x as u32);
                        bounds[1] = bounds[1].min(lo.y as u32);
                        bounds[2] = bounds[2].max(hi.x as u32);
                        bounds[3] = bounds[3].max(hi.y as u32);
                        for y in lo.y as u32..hi.y as u32 {
                            for x in lo.x as u32..hi.x as u32 {
                                let f = (1.
                                    - (vec2(x as f32, y as f32) - center).length_sq()
                                        / (radius * radius))
                                    .max(0.);
                                let v = &mut brush[y as usize * size[0] as usize + x as usize];
                                *v = (*v).max((255. * f * f).round() as u8);
                            }
                        }
                        continue;
                    }
                    heal(
                        pixels,
                        center.x as i32,
                        center.y as i32,
                        radius,
                        (to - from).normalized(),
                        &coverage,
                    );
                }
                prev = Some(to);
            }
            if let Some(burn) = stroke.burn {
                for y in bounds[1]..bounds[3] {
                    for x in bounds[0]..bounds[2] {
                        let ink =
                            std::mem::take(&mut brush[y as usize * size[0] as usize + x as usize]);
                        let pixel = &mut pixels[(x, y)];
                        if ink == 0 || pixel[3] == 0 {
                            continue;
                        }
                        let amount = f32::from(ink) * f32::from(coverage(x, y)) * strength as f32
                            / (255. * 255. * 100.);
                        let gain = (if burn { -amount } else { amount }).exp2();
                        for v in &mut pixel.0[..3] {
                            let a = f32::from(*v);
                            *v = (a * gain * 255. / (255. + a * (gain - 1.))).round() as u8;
                        }
                    }
                }
            }
        }
    }
}

fn heal(
    image: &mut RgbaImage,
    x: i32,
    y: i32,
    radius: f32,
    direction: Vec2,
    coverage: &impl Fn(u32, u32) -> u8,
) {
    let channels = |x: i32, y: i32| {
        image
            .get_pixel_checked(x as u32, y as u32)
            .filter(|p| p[3] > 0)
            .map(|p| p.0)
    };
    if channels(x, y).is_none() {
        return;
    }
    // Compare the ring around the defect with rings around nearby source patches.
    // Candidate centres are over two radii away, so the source stays untouched.
    let offsets: [(i32, i32); 16] = std::array::from_fn(|i| {
        let (s, c) = (std::f32::consts::TAU * i as f32 / 16.).sin_cos();
        (
            (c * (radius + 1.)).round() as i32,
            (s * (radius + 1.)).round() as i32,
        )
    });
    let mut best = None;
    let mut score = f32::INFINITY;
    for (dx, dy) in offsets {
        let (dx, dy) = (
            (dx as f32 * 2.5).round() as i32,
            (dy as f32 * 2.5).round() as i32,
        );
        // Avoid copying a long scratch back into the stroke from farther along it.
        let offset = vec2(dx as f32, dy as f32);
        if offset.dot(direction).abs() > offset.length() * 0.78 {
            continue;
        }
        if channels(x + dx, y + dy).is_none() {
            continue;
        }
        let mut error = 0.;
        let mut count = 0;
        let mut shifts = [[0_i16; 16]; 3];
        for (sx, sy) in offsets {
            if let Some(a) = channels(x + sx, y + sy) {
                if let Some(b) = channels(x + dx + sx, y + dy + sy) {
                    for c in 0..3 {
                        let delta = f32::from(a[c]) - f32::from(b[c]);
                        error += delta * delta;
                        shifts[c][count] = delta as i16;
                    }
                    count += 1;
                } else {
                    error += 3. * 255. * 255.;
                }
            }
        }
        if count > 0 && error < score {
            let shift = shifts.map(|mut samples| {
                let median = samples[..count].select_nth_unstable(count / 2).1;
                f32::from(*median).clamp(-35., 35.)
            });
            best = Some((dx, dy, shift));
            score = error;
        }
    }
    let Some((dx, dy, shift)) = best else { return };
    let r = radius.ceil() as i32;
    for j in (y - r).max(0)..=(y + r).min(image.height() as i32 - 1) {
        for i in (x - r).max(0)..=(x + r).min(image.width() as i32 - 1) {
            let dist = vec2((i - x) as f32, (j - y) as f32).length() / radius;
            if dist >= 1. {
                continue;
            }
            // Sample the neighbourhood normally, but only write inside the selection.
            let weight = coverage(i as u32, j as u32);
            if weight == 0 {
                continue;
            }
            let Some(&src) = image.get_pixel_checked((i + dx) as u32, (j + dy) as u32) else {
                continue;
            };
            let dst = &mut image[(i as u32, j as u32)];
            if dst[3] == 0 || src[3] == 0 {
                continue;
            }
            let mix = ((1. - dist) / 0.38).min(1.) * f32::from(src[3]) / 255.
                * (f32::from(weight) / 255.);
            for c in 0..3 {
                let old = f32::from(dst[c]);
                dst[c] = (old + mix * (f32::from(src[c]) + shift[c] - old)).round() as u8;
            }
        }
    }
}

#[test]
fn edit_area_healing_repairs_spots_and_strokes_with_soft_edges() {
    use image::Rgba;
    let base = Rgba([55, 133, 222, 255]);
    let mut image = RgbaImage::from_pixel(100, 100, base);
    for x in 30..=70 {
        image[(x, 50)] = Rgba([0, 0, 0, 255]);
    }
    image[(0, 0)] = Rgba([255, 255, 255, 255]);
    image[(50, 49)] = Rgba([10, 10, 10, 0]);
    let mut brush = Brush::default();
    brush.dab(eframe::egui::pos2(0.3, 0.5), true, None, None);
    brush.dab(eframe::egui::pos2(0.7, 0.5), false, None, None);
    brush.dab(Pos2::ZERO, true, None, None);
    let mut output = image.clone();
    brush.apply(&mut output);
    assert_eq!(output[(0, 0)], base);
    assert_eq!(output[(50, 49)], image[(50, 49)]);
    assert!(output[(50, 50)][2] > 160);
    assert_eq!(output[(26, 50)], base);
    brush.undo();
    brush.apply(&mut image);
    assert_eq!(image[(0, 0)][0], 255);
    brush.undo();
    assert!(!brush.active());
}
