//! All decorations are generated in output coordinates, behind the photo layer.
use eframe::egui::{self, Color32, Pos2, Rect, Vec2, emath::Rot2, pos2, vec2};
use image::{Rgba, RgbaImage};
use std::f32::consts::TAU;

pub(super) struct Oval {
    center: Pos2,
    axes: Vec2,
    angle: f32,
    rgb: [u8; 3],
}

impl Oval {
    fn new(center: Pos2, axes: Vec2, angle: f32, rgb: [u8; 3]) -> Self {
        Self {
            center,
            axes,
            angle,
            rgb,
        }
    }
    fn disc(center: Pos2, r: f32, rgb: [u8; 3]) -> Self {
        Self::new(center, Vec2::splat(r), 0., rgb)
    }
    pub(super) fn paint(&self, p: &egui::Painter, origin: Pos2, scale: f32) {
        let center = origin + self.center.to_vec2() * scale;
        let axes = self.axes * scale;
        let [r, g, b] = self.rgb;
        let color = Color32::from_rgb(r, g, b);
        if axes.x == axes.y {
            p.circle_filled(center, axes.x, color);
        } else {
            let rot = Rot2::from_angle(self.angle);
            let points = (0..48)
                .map(|i| center + rot * (Vec2::angled(i as f32 * TAU / 48.) * axes))
                .collect();
            p.add(egui::Shape::convex_polygon(
                points,
                color,
                egui::Stroke::NONE,
            ));
        }
    }
    pub(super) fn draw(&self, out: &mut RgbaImage) {
        let inv = Rot2::from_angle(-self.angle);
        let bounds = Rect::from_center_size(self.center, Vec2::splat(2. * self.axes.max_elem()));
        let [r, g, b] = self.rgb;
        for y in bounds.top() as u32..(bounds.bottom().ceil() as u32).min(out.height()) {
            for x in bounds.left() as u32..(bounds.right().ceil() as u32).min(out.width()) {
                let d = inv * (pos2(x as f32 + 0.5, y as f32 + 0.5) - self.center) / self.axes;
                if d.length_sq() <= 1. {
                    out[(x, y)] = Rgba([r, g, b, 255]);
                }
            }
        }
    }
}

pub(super) fn space(art: &mut Vec<Oval>, size: Vec2, sky: [u8; 3]) {
    let side = size.min_elem();
    // Fixed distribution so the stars do not jump while editing.
    for i in 1..=180 {
        let f = vec2(
            (i * 137 % 181) as f32 / 181.,
            (i * i * 23 % 191) as f32 / 191.,
        );
        if f.x.min(1. - f.x) * size.x > side * 0.067 && f.y.min(1. - f.y) * size.y > side * 0.067 {
            continue;
        }
        let c = Pos2::ZERO + size * f;
        let r = side * (0.0009 + 0.00045 * (i % 4) as f32);
        art.push(Oval::disc(c, r, [185, 207, 255]));
        if i % 5 == 0 {
            for a in [0., TAU / 4.] {
                art.push(Oval::new(c, vec2(r * 3.6, r * 0.52), a, [255, 243, 206]));
            }
        }
    }
    let saturn = pos2(0.18 * size.x, 0.038 * side);
    let orbit = vec2(0.052, 0.013) * side;
    art.push(Oval::new(saturn, orbit, -0.32, [255, 211, 152]));
    art.push(Oval::new(saturn, orbit * vec2(0.92, 0.69), -0.32, sky));
    art.push(Oval::disc(saturn, 0.026 * side, [161, 126, 240]));
    art.push(Oval::new(
        saturn + vec2(0., 0.010) * side,
        vec2(0.038, 0.002) * side,
        -0.32,
        [255, 220, 176],
    ));
    let blue = pos2(size.x - 0.039 * side, size.y * 0.78);
    art.push(Oval::disc(blue, 0.024 * side, [68, 151, 219]));
    art.push(Oval::new(
        blue,
        vec2(0.023, 0.004) * side,
        0.45,
        [130, 232, 234],
    ));
    art.push(Oval::disc(
        blue - vec2(0.021, 0.040) * side,
        0.007 * side,
        [238, 239, 255],
    ));
}

// A large collection becomes a field of flowers rather than one tiny ring.
pub(super) fn daisies(art: &mut Vec<Oval>, area: Rect, n: usize, gap: f32) -> Vec<Rect> {
    let groups = n.div_ceil(10);
    let mut slots = Vec::with_capacity(n);
    for (i, cell) in super::render::balanced(area, groups, gap)
        .into_iter()
        .enumerate()
    {
        let count = n / groups + usize::from(i < n % groups);
        let r = cell.size().min_elem() * 0.49;
        let c = cell.center();
        let radius = 0.64 * r;
        let chord = 2. * radius * (TAU / (2. * count as f32)).sin();
        let side = (chord * 0.69 - gap * 0.4).clamp(0.15 * r, 0.55 * r);
        let petals = if count < 5 { 2 * count } else { count };
        for j in 0..petals {
            let a = j as f32 * TAU / petals as f32 - TAU / 4.;
            let p = c + Vec2::angled(a) * radius;
            let axes = vec2(0.35 * r, (0.62 * side).min(0.30 * r));
            art.push(Oval::new(p, axes, a, [226, 177, 102]));
            art.push(Oval::new(p, axes * 0.95, a, [255, 247, 218]));
        }
        art.push(Oval::disc(c, 0.32 * r, [223, 135, 44]));
        art.push(Oval::disc(c, 0.285 * r, [255, 199, 63]));
        for j in 0..10 {
            art.push(Oval::disc(
                c + Vec2::angled(j as f32 * TAU / 10.) * (0.21 * r),
                r * 0.025,
                [239, 157, 41],
            ));
        }
        for j in 0..count {
            let a = j as f32 * TAU / count as f32 - TAU / 4.;
            slots.push(Rect::from_center_size(
                c + Vec2::angled(a) * radius,
                Vec2::splat(side),
            ));
        }
    }
    slots
}

// Photographs trace spiral arms. Use the closest pair to size all frames.
pub(super) fn galaxy(art: &mut Vec<Oval>, area: Rect, n: usize, gap: f32) -> Vec<Rect> {
    let r = area.size().min_elem() * 0.5;
    let center = area.center();
    let arms = if n < 4 {
        1
    } else if n < 17 {
        2
    } else {
        3
    };
    // Lengthen the arms as the wall fills to keep radial and along-arm spacing comparable.
    let turns = ((n as f32 / std::f32::consts::PI).sqrt() / arms as f32).max(0.56);
    let spread = |arm: usize, f: f32| {
        let angle = TAU * (arm as f32 / arms as f32 + turns * f);
        Vec2::angled(angle) * f
    };
    let mut points = vec![Vec2::ZERO];
    let mut distance = 1_f32;
    for i in 0..n - 1 {
        let f = (((i / arms + 1) as f32) / ((n - 1).div_ceil(arms) as f32)).sqrt();
        let p = spread(i % arms, f);
        for &other in &points {
            distance = distance.min((p - other).abs().max_elem());
        }
        points.push(p);
    }
    let scale = r / (1. + 0.62 * distance);
    let side = (scale * distance * 0.94 - gap * 0.5).max(scale * distance * 0.7);
    for i in 1..=320 {
        let f = (i as f32 / 320.).sqrt();
        let jitter = vec2(
            (i * 43 % 59) as f32 / 59. - 0.5,
            (i * 71 % 107) as f32 / 107. - 0.5,
        );
        let p = center + (spread(i % arms, f) + jitter * 0.22) * scale;
        if area.contains(p) {
            let ink = if i % 5 == 0 {
                [255, 217, 154]
            } else {
                [156, 155, 249]
            };
            art.push(Oval::disc(
                p,
                r * if i % 7 == 0 { 0.007 } else { 0.003 },
                ink,
            ));
        }
    }
    points
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            Rect::from_center_size(
                center + p * scale,
                Vec2::splat(if i == 0 { side * 1.1 } else { side }),
            )
        })
        .collect()
}

// Hang each print by its actual rotated top edge. The cord stays behind
// the paper and the wooden clothes pegs go on top.
pub(super) fn clothesline(
    art: &mut Vec<Oval>,
    front: &mut Vec<Oval>,
    area: Rect,
    n: usize,
    gap: f32,
) -> Vec<Rect> {
    let lines = (n as f32 / area.aspect_ratio())
        .sqrt()
        .round()
        .clamp(1., n as f32) as usize;
    let mut slots = Vec::with_capacity(n);
    for (row, band) in super::render::rows(area, lines, lines, gap * 0.35)
        .into_iter()
        .enumerate()
    {
        let count = n / lines + usize::from(row < n % lines);
        let h = band.height();
        let sag = h * 0.117;
        let point = |f: f32| {
            pos2(
                band.left() + f * band.width(),
                band.top() + h * 0.115 + 4. * sag * f * (1. - f),
            )
        };
        let sections = (count * 8).max(28);
        for j in 0..sections {
            let a = point(j as f32 / sections as f32);
            let b = point((j + 1) as f32 / sections as f32);
            let mid = a.lerp(b, 0.5);
            let size = vec2((b - a).length() * 0.85, h * 0.007);
            art.push(Oval::new(mid, size, (b - a).angle(), [116, 70, 42]));
            art.push(Oval::new(
                mid - vec2(0., h * 0.003),
                size * vec2(1., 0.45),
                (b - a).angle(),
                [229, 179, 112],
            ));
        }
        for cell in super::render::rows(band, count, 1, gap * 0.65) {
            let index = slots.len();
            let tilt = super::shapes::tilt(index);
            let rot = Rot2::from_angle(tilt);
            let space = Rect::from_center_size(cell.center(), vec2(cell.width(), h * 0.79));
            let slot = super::shapes::print_slot(space, index);
            let hook = slot.center() + rot * vec2(0., -slot.height() * 0.55);
            let peg = point((hook.x - band.left()) / band.width());
            slots.push(slot.translate(peg - hook));
            let u = slot.height();
            let size = vec2(0.035, 0.116) * u;
            let wood = if index % 3 == 1 {
                [235, 154, 89]
            } else {
                [255, 201, 123]
            };
            front.push(Oval::new(peg, size, tilt, [126, 73, 37]));
            front.push(Oval::new(
                peg - rot * vec2(0.004, 0.) * u,
                size * vec2(0.76, 0.97),
                tilt,
                wood,
            ));
            front.push(Oval::disc(peg, u * 0.021, [85, 79, 77]));
            front.push(Oval::disc(peg, u * 0.011, [237, 234, 222]));
        }
    }
    slots
}

// A satin door, inset gasket and raised handle behind the tilted prints.
// The same vector highlights and shadows are used in previews and exports.
pub(super) fn fridge(
    mats: &mut Vec<(Rect, [u8; 3])>,
    front: &mut Vec<Oval>,
    area: Rect,
    n: usize,
    gap: f32,
    tint: [u8; 3],
) -> Vec<Rect> {
    let side = area.size().min_elem();
    let metal = |light: f32| {
        std::array::from_fn(|i| {
            (tint[i] as f32 * 0.27 + [133., 142., 150.][i] + light).clamp(0., 255.) as u8
        })
    };
    let mut band = |x: f32, w: f32, y: f32, h: f32, light: f32| {
        let start = area.min + vec2(x, y) * area.size();
        mats.push((
            Rect::from_min_size(start, vec2(w, h) * area.size()).intersect(area),
            metal(light),
        ));
    };
    for j in 0..96 {
        let x = j as f32 / 96.;
        let sheen = (x * TAU - 1.).sin() * 17. + (x * TAU * 2.).cos() * 6.;
        band(x, 1. / 96., 0., 1., sheen);
    }
    for (x, w, light) in [
        (0., 0.004, 27.),
        (0.996, 0.004, -42.),
        (0.046, 0.006, -81.),
        (0.052, 0.003, 33.),
    ] {
        band(x, w, 0., 1., light);
    }
    for (x, w, light) in [
        (0.013, 0.022, -69.),
        (0.012, 0.019, -15.),
        (0.015, 0.01, 38.),
    ] {
        band(x, w, 0.24, 0.45, light);
    }
    let mut board = area.shrink(side * 0.016);
    board.min.x += area.width() * 0.055;
    let rows = (n as f32 / board.aspect_ratio())
        .sqrt()
        .round()
        .clamp(1., n as f32) as usize;
    let colors = [
        [234u8, 69, 78],
        [36, 171, 171],
        [254, 179, 39],
        [88, 122, 233],
        [171, 100, 202],
        [89, 172, 81],
    ];
    super::render::rows(board, n, rows, gap * 0.65)
        .into_iter()
        .enumerate()
        .map(|(i, cell)| {
            let slot = super::shapes::print_slot(cell, i);
            let d = slot.height();
            let r = d * 0.066;
            let c = slot.center()
                + Rot2::from_angle(super::shapes::tilt(i))
                    * vec2(slot.width() * [-0.24, 0.08, 0.22, -0.06][i % 4], -0.509 * d);
            let color = colors[(i + i / 6) % colors.len()];
            for (dy, scale, ink) in [
                (0.23, 1.04, [74, 76, 84]),
                (0.10, 1., color.map(|v| v / 2)),
                (0., 0.97, color),
                (-0.14, 0.77, color.map(|v| v.saturating_add(16))),
            ] {
                front.push(Oval::disc(c + vec2(0., dy * r), r * scale, ink));
            }
            front.push(Oval::new(
                c - vec2(0.25, 0.52) * r,
                vec2(0.34, 0.14) * r,
                -0.42,
                [255, 247, 229],
            ));
            slot
        })
        .collect()
}
