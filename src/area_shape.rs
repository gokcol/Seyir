//! Shape geometry lives in area-local coordinates. The preview and full-sized
//! renderer use the same antialiased paths, including concave polygons.
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use resvg::tiny_skia::{self, FillRule, Mask, PathBuilder, Transform};

/// Rotate in pixels, before converting back to normalized image coordinates.
/// The frame can extend beyond the photo. Only allocate the visible pixels.
#[derive(PartialEq)]
pub(super) struct Placement {
    pub(super) bounds: [u32; 4],
    pub(super) size: Vec2,
    center: Vec2,
    axes: Vec2,
}

impl Placement {
    pub(super) fn new([x, y, w, h]: [u32; 4], angle: f32, canvas: [u32; 2]) -> Self {
        let (s, c) = f64::from(angle).to_radians().sin_cos();
        let axes = vec2(c as f32, s as f32);
        let size = vec2(w as f32, h as f32);
        let center = vec2(x as f32, y as f32) + size * 0.5;
        let half = (size * axes.x.abs() + vec2(size.y, size.x) * axes.y.abs()) * 0.5;
        let min = (center - half).floor().max(Vec2::ZERO);
        let max = (center + half)
            .ceil()
            .min(vec2(canvas[0] as f32, canvas[1] as f32));
        let span = max - min;
        Self {
            bounds: [min.x as u32, min.y as u32, span.x as u32, span.y as u32],
            size,
            center: center - min,
            axes,
        }
    }

    pub(super) fn project(&self, point: Vec2) -> Vec2 {
        let local = (point - Vec2::splat(0.5)) * self.size;
        self.center + self.axes * local.x - self.axes.rot90() * local.y
    }

    // Remap an image-space brush point through the old and new selection.
    pub(super) fn map_from(&self, old: &Self, point: Vec2) -> Vec2 {
        let origin = |p: &Self| vec2(p.bounds[0] as f32, p.bounds[1] as f32) + p.center;
        let delta = point - origin(old);
        if self.size == old.size && self.axes == old.axes {
            return point + (origin(self) - origin(old));
        }
        let local = vec2(delta.dot(old.axes), -delta.dot(old.axes.rot90())) / old.size;
        let scaled = local * self.size;
        origin(self) + self.axes * scaled.x - self.axes.rot90() * scaled.y
    }

    pub(super) fn local(&self, col: u32, row: u32) -> Vec2 {
        let d = vec2(col as f32 + 0.5, row as f32 + 0.5) - self.center;
        vec2(d.dot(self.axes), -d.dot(self.axes.rot90()))
    }

    pub(super) fn feather(&self, col: u32, row: u32) -> f32 {
        let edge = self.size * 0.5 - self.local(col, row).abs();
        (edge.min_elem() / (self.size.min_elem() * super::SOFT_EDGE)).clamp(0., 1.)
    }

    // Coordinates of the entire canvas relative to the unclipped selection.
    // Keep vignette centred on that selection even at the photo's edge.
    pub(super) fn color_region(&self, canvas: (u32, u32)) -> Rect {
        let size =
            self.size * self.axes.x.abs() + vec2(self.size.y, self.size.x) * self.axes.y.abs();
        let center = self.center + vec2(self.bounds[0] as f32, self.bounds[1] as f32);
        let origin = size * 0.5 - center;
        let end = origin + vec2(canvas.0 as f32, canvas.1 as f32);
        Rect::from_min_max((origin / size).to_pos2(), (end / size).to_pos2())
    }
}

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Shape {
    #[default]
    Rectangle,
    Ellipse,
    Polygon(Vec<Pos2>),
    Freehand(Vec<Pos2>),
    // Even-odd rings describe holes and disjoint islands in a single area.
    Combined(std::sync::Arc<[Vec<Pos2>]>),
}

impl Shape {
    pub(crate) fn polygon(points: &[Pos2]) -> Option<(Self, Rect)> {
        if points.len() < 3 {
            return None;
        }
        let bounds = Rect::from_points(points);
        if !bounds.is_positive() {
            return None;
        }
        let vertices: Vec<_> = points
            .iter()
            .map(|p| ((*p - bounds.min) / bounds.size()).to_pos2())
            .collect();
        let edge = vertices[1] - vertices[0];
        if !vertices
            .iter()
            .skip(2)
            .any(|p| edge.rot90().dot(*p - vertices[0]).abs() > 1e-5)
        {
            return None;
        }
        Some((Self::Polygon(vertices), bounds))
    }

    pub(crate) fn empty(&self) -> bool {
        matches!(self, Self::Combined(paths) if paths.is_empty())
    }

    pub(crate) fn contours(&self) -> Vec<Vec<Pos2>> {
        match self {
            Self::Rectangle => vec![vec![pos2(0., 0.), pos2(1., 0.), pos2(1., 1.), pos2(0., 1.)]],
            Self::Ellipse => vec![
                (0..192)
                    .map(|i| {
                        pos2(0.5, 0.5) + Vec2::angled(i as f32 * std::f32::consts::TAU / 192.) * 0.5
                    })
                    .collect(),
            ],
            Self::Polygon(v) | Self::Freehand(v) => vec![v.clone()],
            Self::Combined(paths) => paths.to_vec(),
        }
    }

    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Polygon(_) => "Polygon",
            Self::Freehand(_) => "Draw",
            Self::Combined(_) if self.empty() => "Empty selection",
            Self::Combined(_) => "Selection",
        }
    }

    pub(crate) fn contains(&self, rect: Rect, point: Pos2) -> bool {
        if !rect.is_positive() || !rect.contains(point) {
            return false;
        }
        let p = ((point - rect.min) / rect.size()).to_pos2();
        let contains = |vertices: &[Pos2]| {
            let mut inside = false;
            let Some(mut prev) = vertices.last().copied() else {
                return false;
            };
            for &v in vertices {
                if (v.y > p.y) != (prev.y > p.y)
                    && p.x < prev.x + (v.x - prev.x) * (p.y - prev.y) / (v.y - prev.y)
                {
                    inside = !inside;
                }
                prev = v;
            }
            inside
        };
        match self {
            Self::Rectangle => true,
            Self::Ellipse => (p - pos2(0.5, 0.5)).length_sq() <= 0.25,
            Self::Polygon(vertices) | Self::Freehand(vertices) => contains(vertices),
            Self::Combined(paths) => paths
                .iter()
                .fold(false, |inside, path| inside ^ contains(path)),
        }
    }

    pub(crate) fn outline(&self, painter: &egui::Painter, rect: Rect, stroke: Stroke) {
        match self {
            Self::Rectangle => {
                painter.rect_stroke(rect, 2., stroke, egui::StrokeKind::Middle);
            }
            Self::Ellipse => {
                painter.add(egui::Shape::ellipse_stroke(
                    rect.center(),
                    rect.size() * 0.5,
                    stroke,
                ));
            }
            _ => {
                for contour in self.contours() {
                    let points = contour
                        .iter()
                        .map(|p| rect.min + p.to_vec2() * rect.size())
                        .collect();
                    painter.add(egui::Shape::closed_line(points, stroke));
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn tint_image(&self, size: [u32; 2]) -> egui::ColorImage {
        self.mask_tint(size, &MaskEdit::default())
    }
    pub(crate) fn mask_tint(&self, [w, h]: [u32; 2], edit: &MaskEdit) -> egui::ColorImage {
        let frame = Placement::new([0, 0, w, h], 0., [w, h]);
        let coverage = self.coverage(&frame).modulate(&frame, edit);
        let mut pixels = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                pixels.push(Color32::from_white_alpha(coverage.at(x, y)));
            }
        }
        egui::ColorImage::new([w as usize, h as usize], pixels)
    }

    /// Keep straight RGB at partially covered edges. Clear hidden colour as
    /// well as alpha outside the cutout, including on an already transparent input.
    pub(crate) fn cut_out(&self, pixels: &mut image::RgbaImage) {
        if matches!(self, Self::Rectangle) {
            return;
        }
        let (w, h) = pixels.dimensions();
        let coverage = self.coverage(&Placement::new([0, 0, w, h], 0., [w, h]));
        for (x, y, p) in pixels.enumerate_pixels_mut() {
            let alpha = u16::from(p[3]) * u16::from(coverage.at(x, y));
            p[3] = ((alpha + 127) / 255) as u8;
            if p[3] == 0 {
                p.0 = [0; 4];
            }
        }
    }

    pub(crate) fn merge_crop_coverage(
        &self,
        alpha: &mut [u8],
        [stride, _]: [u32; 2],
        [left, top, w, h]: [u32; 4],
    ) {
        let coverage = self.coverage(&Placement::new([0, 0, w, h], 0., [w, h]));
        for y in 0..h {
            let offset = ((top + y) * stride + left) as usize;
            for (x, a) in alpha[offset..offset + w as usize].iter_mut().enumerate() {
                *a = (*a).max(coverage.at(x as u32, y));
            }
        }
    }

    pub(super) fn coverage(&self, frame: &Placement) -> Coverage {
        let [_, _, w, h] = frame.bounds;
        let dims = frame.size;
        let axes = frame.axes;
        let path = match self {
            Self::Rectangle if axes == Vec2::X => return Coverage::Full,
            Self::Rectangle => {
                tiny_skia::Rect::from_xywh(0., 0., dims.x, dims.y).map(PathBuilder::from_rect)
            }
            Self::Ellipse => {
                tiny_skia::Rect::from_xywh(0., 0., dims.x, dims.y).and_then(PathBuilder::from_oval)
            }
            _ => {
                let mut builder = PathBuilder::new();
                for vertices in self.contours() {
                    for (idx, v) in vertices.iter().enumerate() {
                        let Vec2 { x, y } = v.to_vec2() * dims;
                        if idx == 0 {
                            builder.move_to(x, y);
                        } else {
                            builder.line_to(x, y);
                        }
                    }
                    builder.close();
                }
                builder.finish()
            }
        };
        let Some(mut mask) = Mask::new(w, h) else {
            return Coverage::Empty;
        };
        if let Some(path) = path {
            let shift = frame.center - (dims.x * axes - dims.y * axes.rot90()) * 0.5;
            let transform = Transform::from_row(axes.x, axes.y, -axes.y, axes.x, shift.x, shift.y);
            mask.fill_path(&path, FillRule::EvenOdd, true, transform);
        }
        Coverage::Path { w, mask }
    }
}

pub(super) enum Coverage {
    Empty,
    Full,
    Path { w: u32, mask: Mask },
}

impl Coverage {
    // Two-pass chamfer distance from the exterior, including the implicit
    // one-pixel border outside the allocation. Never bleed beyond the mask.
    pub(super) fn soften(self, frame: &Placement, amount: u8) -> Self {
        if amount == 0 {
            return self;
        }
        let [_, _, w, h] = frame.bounds;
        let radius = frame.size.min_elem() * f32::from(amount) / 400.;
        if w == 0 || h == 0 || radius < 0.5 {
            return self;
        }
        let mut mask = match self {
            Self::Full => {
                let Some(mut m) = Mask::new(w, h) else {
                    return Self::Empty;
                };
                m.data_mut().fill(255);
                m
            }
            Self::Path { mask, .. } => mask,
            Self::Empty => return Self::Empty,
        };
        let stride = w as usize;
        let n = mask.data().len();
        let mut d = vec![u16::MAX; n];
        for (i, &a) in mask.data().iter().enumerate() {
            let x = i % stride;
            d[i] = if a == 0 {
                0
            } else if a < 255 || i < stride || x == 0 || x + 1 == stride || i + stride >= n {
                3
            } else {
                d[i - 1]
                    .min(d[i - stride])
                    .saturating_add(3)
                    .min(d[i - stride - 1].min(d[i - stride + 1]).saturating_add(4))
            };
        }
        for i in (0..n).rev() {
            if d[i] > 3 {
                d[i] = d[i]
                    .min(d[i + 1].min(d[i + stride]).saturating_add(3))
                    .min(d[i + stride - 1].min(d[i + stride + 1]).saturating_add(4));
            }
            let t = ((f32::from(d[i]) / 3. - 0.5) / radius).clamp(0., 1.);
            let a = &mut mask.data_mut()[i];
            *a = (f32::from(*a) * t * t * (3. - 2. * t)).round() as u8;
        }
        Self::Path { w, mask }
    }
    pub(super) fn at(&self, i: u32, j: u32) -> u8 {
        match self {
            Self::Empty => 0,
            Self::Full => 255,
            Self::Path { w, mask } => mask.data()[(j * w + i) as usize],
        }
    }
}

/// Blend in premultiplied space so transparent edges keep the intended colour.
pub(super) fn blend(
    before: image::Rgba<u8>,
    after: image::Rgba<u8>,
    weight: u8,
) -> image::Rgba<u8> {
    if weight == 0 || before == after {
        return before;
    }
    if weight == 255 {
        return after;
    }
    let alpha = u32::from(after[3]) * u32::from(weight);
    let back = u32::from(before[3]) * u32::from(255 - weight);
    let total = alpha + back;
    if total == 0 {
        return before;
    }
    let mut out = before;
    for c in 0..3 {
        out[c] =
            ((u32::from(before[c]) * back + u32::from(after[c]) * alpha + total / 2) / total) as u8;
    }
    out[3] = ((total + 127) / 255) as u8;
    out
}

#[test]
fn feather_fades_inwards_on_curves_rectangles_and_rotated_polygons() {
    for shape in [
        Shape::Rectangle,
        Shape::Ellipse,
        Shape::Polygon(vec![pos2(0., 0.), pos2(1., 0.), pos2(0.5, 1.)]),
    ] {
        for rotation in [0., 27.] {
            let frame = Placement::new([40, 40, 80, 80], rotation, [160, 160]);
            let hard = shape.coverage(&frame);
            let mask = shape.coverage(&frame).soften(&frame, 60);
            let [_, _, w, h] = frame.bounds;
            assert_eq!(mask.at(w / 2, h / 2), 255);
            let mut softened = 0;
            for x in 0..w {
                for y in 0..h {
                    let value = mask.at(x, y);
                    assert!(value <= hard.at(x, y));
                    if value > 0 && value < hard.at(x, y) {
                        softened += 1;
                    }
                }
            }
            assert!(softened > 100);
        }
    }
}

// Weight in the frame's own coordinates so resizing or rotating never bakes a
// low-resolution mask into an editable version.
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct MaskEdit {
    pub(crate) gradient: Option<i16>,
    dabs: std::sync::Arc<Vec<(Pos2, u8)>>,
}
impl MaskEdit {
    pub(crate) fn valid(&self) -> bool {
        self.gradient
            .is_none_or(|angle| (-180..=180).contains(&angle))
            && self.dabs.len() <= 16384
            && self.dabs.iter().all(|(p, r)| {
                p.is_finite() && p.x.abs() <= 2. && p.y.abs() <= 2. && (1..=30).contains(r)
            })
    }
    pub(crate) fn empty(&self) -> bool {
        self.gradient.is_none() && self.dabs.is_empty()
    }
    pub(crate) fn bytes(&self) -> usize {
        std::mem::size_of_val(self.dabs.as_slice())
    }
    pub(crate) fn clear_erasing(&mut self) {
        self.dabs = Default::default();
    }
    pub(crate) fn dab(&mut self, p: Pos2, radius: u8) {
        if self.dabs.len() < 16384 && p.x.abs() <= 2. && p.y.abs() <= 2. {
            std::sync::Arc::make_mut(&mut self.dabs).push((p, radius));
        }
    }
}
impl Coverage {
    pub(super) fn modulate(self, frame: &Placement, edit: &MaskEdit) -> Self {
        if edit.empty() {
            return self;
        }
        let [_, _, w, h] = frame.bounds;
        let mut mask = match self {
            Self::Full => {
                let Some(mut m) = Mask::new(w, h) else {
                    return Self::Empty;
                };
                m.data_mut().fill(255);
                m
            }
            Self::Path { mask, .. } => mask,
            Self::Empty => return Self::Empty,
        };
        if let Some(angle) = edit.gradient {
            let axis = Vec2::angled(f32::from(angle).to_radians());
            let slope = axis / frame.size.dot(axis.abs()).max(1.);
            for (i, value) in mask.data_mut().iter_mut().enumerate() {
                let pos = frame.local(i as u32 % w, i as u32 / w);
                *value = (f32::from(*value) * (0.5 + pos.dot(slope)).clamp(0., 1.)).round() as u8;
            }
        }
        for &(pt, percent) in edit.dabs.iter() {
            let c = frame.project(pt.to_vec2());
            let radius = (frame.size.min_elem() * f32::from(percent) * 0.01).max(1.);
            let from = (c - Vec2::splat(radius)).floor().max(Vec2::ZERO);
            let to = (c + Vec2::splat(radius))
                .ceil()
                .min(vec2(w as f32, h as f32));
            for y in from.y as u32..to.y as u32 {
                for x in from.x as u32..to.x as u32 {
                    let d =
                        (vec2(x as f32 + 0.5, y as f32 + 0.5) - c).length_sq() / (radius * radius);
                    if d < 1. {
                        let value = &mut mask.data_mut()[(y * w + x) as usize];
                        *value = (f32::from(*value) * (1. - 0.68 * (1. - d).powi(2))).round() as u8;
                    }
                }
            }
        }
        Self::Path { mask, w }
    }
}

#[test]
fn erased_gradient_round_trips_and_tracks_the_rotated_area_at_any_resolution() {
    let mut mask = MaskEdit {
        gradient: Some(0),
        ..Default::default()
    };
    let old = mask.clone();
    mask.dab(pos2(0.5, 0.5), 19);
    let mask: MaskEdit = serde_json::from_slice(&serde_json::to_vec(&mask).unwrap()).unwrap();
    assert!(mask.valid());
    assert_eq!(old.bytes(), 0);
    for size in [100, 300] {
        for angle in [0., 90.] {
            let placement = Placement::new([0, 0, size, size], angle, [size, size]);
            let data = Shape::Ellipse
                .coverage(&placement)
                .modulate(&placement, &mask);
            let mid = size / 2;
            let (a, b) = if angle == 0. {
                ((size / 4, mid), (size * 3 / 4, mid))
            } else {
                ((mid, size / 4), (mid, size * 3 / 4))
            };
            assert!(data.at(a.0, a.1) < 78 && data.at(b.0, b.1) > 176);
            assert!(data.at(mid, mid) < 48);
            assert_eq!(data.at(0, 0), 0);
        }
    }
    assert!(
        !MaskEdit {
            gradient: Some(181),
            ..old
        }
        .valid()
    );
}
