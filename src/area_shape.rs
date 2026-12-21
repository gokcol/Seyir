//! Shape geometry lives in area-local coordinates. The preview and full-sized
//! renderer use the same antialiased paths, including concave polygons.
use eframe::egui::{self, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use resvg::tiny_skia::{self, FillRule, Mask, PathBuilder, Transform};

#[derive(Clone, Default, PartialEq)]
pub(crate) enum Shape {
    #[default]
    Rectangle,
    Ellipse,
    Polygon(Vec<Pos2>),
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

    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Polygon(_) => "Polygon",
        }
    }

    pub(crate) fn contains(&self, rect: Rect, point: Pos2) -> bool {
        if !rect.is_positive() || !rect.contains(point) {
            return false;
        }
        let p = ((point - rect.min) / rect.size()).to_pos2();
        match self {
            Self::Rectangle => true,
            Self::Ellipse => (p - pos2(0.5, 0.5)).length_sq() <= 0.25,
            Self::Polygon(vertices) => {
                let mut inside = false;
                let mut prev = vertices[vertices.len() - 1];
                for &v in vertices {
                    if (prev.y > p.y) != (v.y > p.y)
                        && p.x < prev.x + (v.x - prev.x) * (p.y - prev.y) / (v.y - prev.y)
                    {
                        inside = !inside;
                    }
                    prev = v;
                }
                inside
            }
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
            Self::Polygon(vertices) => {
                let points = vertices
                    .iter()
                    .map(|p| rect.min + p.to_vec2() * rect.size())
                    .collect();
                painter.add(egui::Shape::closed_line(points, stroke));
            }
        }
    }

    pub(super) fn coverage(&self, x: u32, y: u32, w: u32, h: u32) -> Coverage {
        let dims = vec2(w as f32, h as f32);
        let path = match self {
            Self::Rectangle => return Coverage::Full,
            Self::Ellipse => {
                tiny_skia::Rect::from_xywh(0., 0., dims.x, dims.y).and_then(PathBuilder::from_oval)
            }
            Self::Polygon(vertices) => {
                let mut builder = PathBuilder::new();
                for (idx, v) in vertices.iter().enumerate() {
                    let Vec2 { x, y } = v.to_vec2() * dims;
                    if idx == 0 {
                        builder.move_to(x, y);
                    } else {
                        builder.line_to(x, y);
                    }
                }
                builder.close();
                builder.finish()
            }
        };
        let Some(mut mask) = Mask::new(w, h) else {
            return Coverage::Empty;
        };
        if let Some(path) = path {
            mask.fill_path(&path, FillRule::EvenOdd, true, Transform::identity());
        }
        Coverage::Path { x, y, w, mask }
    }
}

pub(super) enum Coverage {
    Empty,
    Full,
    Path { x: u32, y: u32, w: u32, mask: Mask },
}

impl Coverage {
    pub(super) fn at(&self, i: u32, j: u32) -> u8 {
        match self {
            Self::Empty => 0,
            Self::Full => 255,
            Self::Path { x, y, w, mask } => mask.data()[((j - y) * w + i - x) as usize],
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
