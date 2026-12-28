//! Shared contours and instant-print transforms for the canvas and export.
use super::render::Template;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2, emath::Rot2, pos2, vec2};
use image::{Pixel, Rgba, RgbaImage, imageops};

#[derive(Clone, Copy)]
pub(super) struct Cutout {
    pub template: Template,
    pub area: Rect,
}

impl Cutout {
    // Distances from the centre line, in units of half the width. Two
    // intervals per scanline let the two lobes of the heart meet smoothly.
    fn profile(self, y: f32) -> (f32, f32) {
        let t = (2. * y - 1.).abs().min(1.);
        let outer = match self.template {
            Template::Diamond => 1. - t,
            Template::Hexagon => 1. - t * 0.5,
            Template::Circle => (1. - t * t).sqrt(),
            Template::Heart if y < 0.28 => {
                let dy = 1. - y / 0.28;
                let r = 0.52 * (1. - dy * dy).max(0.).sqrt();
                return ((0.48 - r).max(0.), 0.48 + r);
            }
            Template::Heart => {
                let v = (y - 0.28) / 0.72;
                1. - v * v * (2. - v)
            }
            _ => unreachable!(),
        };
        (0., outer)
    }

    fn edges(self, y: f32) -> [f32; 4] {
        let (inner, outer) = self.profile(y.clamp(0., 1.));
        [-outer, -inner, inner, outer].map(|x| self.area.center().x + x * self.area.width() * 0.5)
    }

    pub(super) fn contains(self, p: Pos2) -> bool {
        let [a, b, c, d] = self.edges((p.y - self.area.top()) / self.area.height());
        self.area.contains(p) && ((a..=b).contains(&p.x) || (c..=d).contains(&p.x))
    }

    // Allocate by usable row width. A rectangular grid behind a heart or
    // diamond would hide entire photos at the corners.
    pub(super) fn slots(self, n: usize, gap: f32) -> Vec<Rect> {
        let lines = if n == 2 {
            1
        } else {
            (n as f32 * 1.25).sqrt().round() as usize
        };
        let step = (self.area.height() + gap) / lines as f32;
        let mut bands = Vec::with_capacity(lines);
        for i in 0..lines {
            let top = self.area.top() + i as f32 * step;
            let bottom = top + step - gap;
            let y = |v: f32| ((v - self.area.top()) / self.area.height()).clamp(0., 1.);
            let widest: f32 = if self.template == Template::Heart {
                0.28
            } else {
                0.5
            };
            let [a, _, _, d] = self.edges(widest.clamp(y(top), y(bottom)));
            let (_, outer) = self.profile(y((top + bottom) * 0.5));
            let (inner, _) = self.profile(y(bottom));
            bands.push((
                Rect::from_min_max(pos2(a, top), pos2(d, bottom)),
                outer - inner,
                inner,
            ));
        }
        let total: f32 = bands.iter().map(|b| b.1).sum();
        let mut sum = 0.;
        let mut slots = Vec::with_capacity(n);
        for (i, (band, weight, inner)) in bands.into_iter().enumerate() {
            sum += weight;
            let end = ((n as f32 * sum / total).round() as usize)
                .clamp(slots.len() + 1, n - (lines - i - 1));
            let count = end - slots.len();
            if inner > 0. && count >= 2 {
                let mut half = band;
                half.max.x = band.center().x - (inner * band.width()).max(gap) * 0.5;
                slots.extend(super::render::rows(half, count / 2, 1, gap));
                half = half.translate(vec2(band.right() - half.right(), 0.));
                slots.extend(super::render::rows(half, count - count / 2, 1, gap));
            } else {
                slots.extend(super::render::rows(band, count, 1, gap));
            }
        }
        slots
    }

    // Draw three strips of paper around the photos, using the same silhouette
    // at thumbnail and full preview sizes. No intermediate photo textures.
    pub(super) fn paint(
        self,
        painter: &egui::Painter,
        fill: Color32,
        paper: Rect,
        texture: Option<egui::TextureId>,
    ) {
        let mut mesh = egui::Mesh::default();
        let steps = self.area.height().ceil().clamp(32., 512.) as u32;
        for i in 0..=steps {
            let f = i as f32 / steps as f32;
            let y = self.area.top() + f * self.area.height();
            let [a, b, c, d] = self.edges(f);
            for x in [self.area.left(), a, b, c, d, self.area.right()] {
                mesh.colored_vertex(pos2(x, y), fill);
            }
            if i > 0 {
                for k in [0, 2, 4] {
                    let v = 6 * (i - 1) + k;
                    mesh.add_triangle(v, v + 1, v + 6);
                    mesh.add_triangle(v + 6, v + 1, v + 7);
                }
            }
        }
        if let Some(id) = texture {
            mesh.texture_id = id;
            for vertex in &mut mesh.vertices {
                vertex.uv = ((vertex.pos - paper.min) / paper.size()).to_pos2();
                vertex.color = Color32::WHITE;
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    pub(super) fn mask(self, image: &mut RgbaImage, sample: impl Fn(u32, u32) -> Rgba<u8>) {
        for y in self.area.top() as u32..self.area.bottom() as u32 {
            let [a, b, c, d] = self.edges((y as f32 + 0.5 - self.area.top()) / self.area.height());
            for (lo, hi) in [(self.area.left(), a), (b, c), (d, self.area.right())] {
                if hi <= lo {
                    continue;
                }
                for x in lo.floor() as u32..hi.ceil() as u32 {
                    let paper = sample(x, y);
                    let coverage = hi.min(x as f32 + 1.) - lo.max(x as f32);
                    if coverage >= 1. {
                        image[(x, y)] = paper;
                    } else {
                        let mut shade = paper;
                        shade[3] = (255. * coverage).round() as u8;
                        image[(x, y)].blend(&shade);
                    }
                }
            }
        }
    }
}

// The tilt belongs to the position, so shuffling does not move the paper.
pub(super) fn tilt(i: usize) -> f32 {
    const DEGREES: [f32; 9] = [-8., 4., -5., 6., -3., 9., -6., 7., -4.];
    DEGREES[i % DEGREES.len()].to_radians()
}

pub(super) fn print_slot(cell: Rect, i: usize) -> Rect {
    let angle = tilt(i);
    let ratio = cell.aspect_ratio().clamp(0.8, 1.28);
    let frame = vec2(ratio + 0.10, 1.23);
    let half = angle.cos() * frame + angle.sin().abs() * vec2(frame.y, frame.x);
    let scale = (cell.size() / (half + Vec2::splat(0.055))).min_elem();
    let offset = Rot2::from_angle(angle) * vec2(0., -0.065 * scale);
    Rect::from_center_size(cell.center() + offset, vec2(ratio, 1.) * scale)
}

fn border(slot: Rect) -> Rect {
    let pad = slot.height() * 0.05;
    Rect::from_min_max(slot.min - Vec2::splat(pad), slot.max + vec2(pad, pad * 3.6))
}

pub(super) fn outline(slot: Rect, i: usize, frame: bool) -> Vec<Pos2> {
    let r = if frame { border(slot) } else { slot };
    let rot = Rot2::from_angle(tilt(i));
    [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
    .map(|p| slot.center() + rot * (p - slot.center()))
    .to_vec()
}

pub(super) fn paint_print(painter: &egui::Painter, slot: Rect, i: usize) {
    let paper = outline(slot, i, true);
    let shadow = paper
        .iter()
        .map(|&p| p + vec2(0., slot.height() * 0.02))
        .collect();
    painter.add(egui::Shape::convex_polygon(
        shadow,
        Color32::from_black_alpha(50),
        egui::Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        paper,
        Color32::from_rgb(255, 253, 247),
        egui::Stroke::NONE,
    ));
}

pub(super) fn stamp(out: &mut RgbaImage, pixels: &RgbaImage, slot: Rect, i: usize) {
    let inverse = Rot2::from_angle(-tilt(i));
    let frame = border(slot);
    let shadow = vec2(0., slot.height() * 0.02);
    let area = Rect::from_points(&outline(slot, i, true));
    for y in area.top().floor() as u32..((area.bottom() + shadow.y).ceil() as u32).min(out.height())
    {
        for x in area.left().floor() as u32..(area.right().ceil() as u32).min(out.width()) {
            let p = pos2(x as f32 + 0.5, y as f32 + 0.5);
            let local = slot.center() + inverse * (p - slot.center());
            let dest = &mut out[(x, y)];
            if frame.contains(local) {
                *dest = Rgba([255, 253, 247, 255]);
                if slot.contains(local) {
                    let source = (local - slot.min - Vec2::splat(0.5))
                        .clamp(Vec2::ZERO, slot.size() - Vec2::splat(1.));
                    if let Some(color) = imageops::interpolate_bilinear(pixels, source.x, source.y)
                    {
                        dest.blend(&color);
                    }
                }
            } else if frame.contains(local - inverse * shadow) {
                dest.blend(&Rgba([0, 0, 0, 50]));
            }
        }
    }
}
