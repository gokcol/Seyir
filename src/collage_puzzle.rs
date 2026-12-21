//! Each pair of neighbouring photos shares one seam, traversed in reverse
//! by the second piece. Keep the uncut grid for layout and the actual
//! outlines for framing, hit testing, painting and export.
use eframe::egui::{self, Color32, Pos2, Rect, TextureId, Vec2, pos2};
use image::RgbaImage;
use resvg::tiny_skia::{FillRule, Mask, PathBuilder, Stroke, Transform};

pub(super) struct Piece {
    pub points: Vec<Pos2>,
    pub bounds: Rect,
    pub seam: f32,
}

pub(super) fn pieces(slots: &[Rect], spacing: u32) -> Vec<Piece> {
    let mut sides = vec![[const { Vec::new() }; 4]; slots.len()];
    let unit = slots
        .iter()
        .map(|r| r.size().min_elem())
        .fold(f32::INFINITY, f32::min);
    // Rows may contain different numbers of photos. Only cut a tab if
    // there is enough common edge for the shoulders on both sides.
    for (i, a) in slots.iter().enumerate() {
        for (j, b) in slots.iter().enumerate().skip(i + 1) {
            if b.top() > a.bottom() {
                break;
            }
            let (side, tangent, center, length) = if a.right() == b.left() && a.top() == b.top() {
                (1, Vec2::Y, a.right_center(), a.height())
            } else if a.bottom() == b.top() {
                let left = a.left().max(b.left());
                let right = a.right().min(b.right());
                (
                    2,
                    -Vec2::X,
                    pos2((left + right) * 0.5, a.bottom()),
                    right - left,
                )
            } else {
                continue;
            };
            if length < unit * 0.44 {
                continue;
            }
            let normal = tangent.rot90() * if (i + side) % 2 == 0 { 1. } else { -1. };
            let scale = unit.min(length);
            // A narrow neck opens into a rounded head. Leave both ends
            // tangent to the straight part of the seam.
            let half = [
                (-0.19, 0.),
                (-0.125, 0.),
                (-0.087, 0.005),
                (-0.069, 0.018),
                (-0.066, 0.033),
                (-0.092, 0.083),
                (-0.096, 0.11),
                (-0.09, 0.14),
                (-0.072, 0.17),
                (-0.04, 0.192),
                (0., 0.2),
            ];
            let tab = half
                .into_iter()
                .chain(half[..10].iter().rev().map(|&(x, y)| (-x, y)))
                .map(|(x, y)| center + (tangent * x + normal * y) * scale)
                .collect::<Vec<_>>();
            sides[i][side].push(tab.clone());
            sides[j][(side + 2) % 4].push(tab.into_iter().rev().collect());
        }
    }
    slots
        .iter()
        .zip(sides)
        .map(|(rect, mut sides)| {
            // The lower edge runs right to left, opposite the photo order.
            sides[2].reverse();
            let mut points = Vec::new();
            for (p, tabs) in [
                rect.left_top(),
                rect.right_top(),
                rect.right_bottom(),
                rect.left_bottom(),
            ]
            .into_iter()
            .zip(sides)
            {
                points.push(p);
                points.extend(tabs.into_iter().flatten());
            }
            let r = Rect::from_points(&points);
            Piece {
                bounds: Rect::from_min_max(r.min.floor(), r.max.ceil()),
                points,
                seam: unit * (0.005 + spacing as f32 * 0.001),
            }
        })
        .collect()
}

impl Piece {
    pub(super) fn project(&mut self, origin: Pos2, scale: f32) {
        let map = |p: Pos2| origin + p.to_vec2() * scale;
        self.bounds = Rect::from_min_max(map(self.bounds.min), map(self.bounds.max));
        for p in &mut self.points {
            *p = map(*p);
        }
        self.seam *= scale;
    }

    pub(super) fn contains(&self, p: Pos2) -> bool {
        self.bounds.contains(p)
            && self
                .points
                .iter()
                .zip(self.points.iter().cycle().skip(1))
                .filter(|&(&a, &b)| {
                    (a.y > p.y) != (b.y > p.y)
                        && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y)
                })
                .count()
                % 2
                == 1
    }

    // A jigsaw outline is concave. Split at its vertex heights into
    // trapezoids, keeping one continuous texture across the piece.
    pub(super) fn paint(
        &self,
        painter: &egui::Painter,
        texture: Option<(TextureId, Rect)>,
        color: Color32,
        paper: Color32,
    ) {
        let mut mesh = egui::Mesh::default();
        if let Some((id, _)) = texture {
            mesh.texture_id = id
        }
        let mut ys = self.points.iter().map(|p| p.y).collect::<Vec<_>>();
        ys.sort_unstable_by(f32::total_cmp);
        ys.dedup();
        let mut crossings = Vec::new();
        for band in ys.windows(2) {
            let (top, bottom) = (band[0], band[1]);
            crossings.clear();
            for (&a, &b) in self.points.iter().zip(self.points.iter().cycle().skip(1)) {
                if a.y.min(b.y) > top || a.y.max(b.y) < bottom {
                    continue;
                }
                let x = |y| a.x + (y - a.y) * (b.x - a.x) / (b.y - a.y);
                crossings.push((x(top), x(bottom)));
            }
            crossings.sort_unstable_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
            for pair in crossings.as_chunks::<2>().0 {
                let [(l, lb), (r, rb)] = [pair[0], pair[1]];
                let start = mesh.vertices.len() as u32;
                for pos in [
                    pos2(l, top),
                    pos2(r, top),
                    pos2(rb, bottom),
                    pos2(lb, bottom),
                ] {
                    let uv = texture.map_or(egui::epaint::WHITE_UV, |(_, uv)| {
                        uv.min + (pos - self.bounds.min) / self.bounds.size() * uv.size()
                    });
                    mesh.vertices.push(egui::epaint::Vertex { pos, uv, color });
                }
                mesh.add_triangle(start, start + 1, start + 2);
                mesh.add_triangle(start, start + 2, start + 3);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
        painter.add(egui::Shape::closed_line(
            self.points.clone(),
            egui::Stroke::new(self.seam, paper),
        ));
    }

    pub(super) fn mask(&self, pixels: &mut RgbaImage) -> Result<(), String> {
        let mut pb = PathBuilder::new();
        for (i, p) in self.points.iter().enumerate() {
            let v = *p - self.bounds.min;
            if i == 0 {
                pb.move_to(v.x, v.y)
            } else {
                pb.line_to(v.x, v.y)
            }
        }
        pb.close();
        let path = pb.finish().ok_or("Invalid puzzle outline")?;
        let mut mask = Mask::new(pixels.width(), pixels.height()).ok_or("Invalid puzzle size")?;
        mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
        if let Some(edge) = path.stroke(
            &Stroke {
                width: self.seam,
                ..Default::default()
            },
            1.,
        ) {
            mask.invert();
            mask.fill_path(&edge, FillRule::Winding, true, Transform::identity());
            mask.invert();
        }
        for (p, &opacity) in pixels.pixels_mut().zip(mask.data()) {
            p[3] = ((u16::from(p[3]) * u16::from(opacity) + 127) / 255) as u8;
        }
        Ok(())
    }
}
