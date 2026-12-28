//! One set of output-space rectangles drives the editor, template cards and export.
use super::{DEFAULT_COUNT, Photo, Plan, art, shapes};
use crate::{decode, output};
use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use image::{GenericImageView, Rgba, RgbaImage, imageops};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub(super) enum Template {
    Grid,
    Spotlight,
    Filmstrip,
    Postcard,
    Scrapbook,
    Mosaic,
    Centerpiece,
    Pinwheel,
    Panorama,
    Columns,
    Custom,
    Daisy,
    Galaxy,
    Scattered,
    Puzzle,
    Clothesline,
    Magnets,
    PhotoStrips,
    Heart,
    Circle,
    Diamond,
    Hexagon,
    Circles,
    Arches,
}
impl Template {
    pub(super) const ALL: [Self; 24] = [
        Self::Grid,
        Self::Spotlight,
        Self::Custom,
        Self::Mosaic,
        Self::Filmstrip,
        Self::Postcard,
        Self::Scrapbook,
        Self::Centerpiece,
        Self::Pinwheel,
        Self::Panorama,
        Self::Columns,
        Self::Heart,
        Self::Daisy,
        Self::Galaxy,
        Self::Puzzle,
        Self::Clothesline,
        Self::Magnets,
        Self::Scattered,
        Self::PhotoStrips,
        Self::Circle,
        Self::Diamond,
        Self::Hexagon,
        Self::Circles,
        Self::Arches,
    ];
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Grid => "Grid",
            Self::Spotlight => "Spotlight",
            Self::Filmstrip => "Filmstrip",
            Self::Postcard => "Postcard",
            Self::Scrapbook => "Scrapbook",
            Self::Mosaic => "Mosaic",
            Self::Centerpiece => "Centerpiece",
            Self::Pinwheel => "Pinwheel",
            Self::Panorama => "Panorama",
            Self::Columns => "Columns",
            Self::Circles => "Circles",
            Self::Arches => "Arches",
            Self::Scattered => "Scattered Prints",
            Self::PhotoStrips => "Photo Strips",
            Self::Heart => "Heart",
            Self::Daisy => "Daisy",
            Self::Galaxy => "Milky Way",
            Self::Puzzle => "Puzzle",
            Self::Clothesline => "Clothesline",
            Self::Magnets => "Fridge Magnets",
            Self::Custom => "Custom",
            Self::Circle => "Circle",
            Self::Diamond => "Diamond",
            Self::Hexagon => "Hexagon",
        }
    }

    pub(super) fn tilted(self) -> bool {
        matches!(self, Self::Scattered | Self::Clothesline | Self::Magnets)
    }

    // Top and bottom corner radii in the same units as the supplied rectangle.
    pub(super) fn radii(self, rect: Rect, corners: u32) -> [f32; 2] {
        let short = rect.size().min_elem();
        let custom = short * corners as f32 / 100.;
        match self {
            Self::Circles | Self::Daisy | Self::Galaxy => [short * 0.5; 2],
            Self::Arches => [short * 0.5, custom],
            _ => [custom; 2],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(in crate::viewer) enum Theme {
    White,
    Midnight,
    Paper,
    Summer,
    Sage,
    Rose,
    Lavender,
    Ocean,
    Space,
}
impl Theme {
    pub(super) const ALL: [Self; 9] = [
        Self::White,
        Self::Midnight,
        Self::Paper,
        Self::Summer,
        Self::Sage,
        Self::Rose,
        Self::Lavender,
        Self::Ocean,
        Self::Space,
    ];
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::White => "Clean White",
            Self::Midnight => "Midnight",
            Self::Paper => "Warm Paper",
            Self::Summer => "Summer",
            Self::Sage => "Sage",
            Self::Rose => "Rose",
            Self::Lavender => "Lavender",
            Self::Ocean => "Ocean",
            Self::Space => "Space theme",
        }
    }
    pub(super) fn palette(self) -> ([u8; 3], [u8; 3], u32) {
        match self {
            Self::White => ([255, 255, 255], [178, 194, 213], 14),
            Self::Midnight => ([21, 26, 44], [155, 145, 230], 10),
            Self::Paper => ([244, 229, 203], [203, 145, 99], 22),
            Self::Summer => ([193, 239, 226], [251, 128, 100], 18),
            Self::Sage => ([220, 231, 213], [83, 128, 99], 19),
            Self::Rose => ([253, 224, 222], [190, 80, 107], 16),
            Self::Lavender => ([231, 223, 252], [122, 94, 185], 20),
            Self::Ocean => ([15, 57, 80], [106, 218, 211], 12),
            Self::Space => ([12, 16, 47], [174, 142, 255], 10),
        }
    }
}

#[derive(Default)]
pub(super) struct Scene {
    pub mats: Vec<(Rect, [u8; 3])>,
    pub art: Vec<art::Oval>,
    pub foreground: Vec<art::Oval>,
    pub puzzle: Vec<super::puzzle::Piece>,
    pub slots: Vec<Rect>,
    pub footer: Option<Rect>,
    pub cutout: Option<shapes::Cutout>,
}

pub(super) fn rows(area: Rect, n: usize, rows: usize, gap: f32) -> Vec<Rect> {
    let mut slots = Vec::with_capacity(n);
    for y in 0..rows {
        let cols = n / rows + usize::from(y < n % rows);
        let step = (area.size() + Vec2::splat(gap)) / vec2(cols as f32, rows as f32);
        for x in 0..cols {
            slots.push(Rect::from_min_max(
                area.min + step * vec2(x as f32, y as f32),
                area.min + step * vec2((x + 1) as f32, (y + 1) as f32) - Vec2::splat(gap),
            ));
        }
    }
    slots
}
pub(super) fn balanced(area: Rect, n: usize, gap: f32) -> Vec<Rect> {
    let lines = (n as f32 / area.aspect_ratio())
        .sqrt()
        .round()
        .clamp(1., n as f32) as usize;
    rows(area, n, lines, gap)
}

// Split along the requested axis, leaving exactly one gap between the two panels.
fn split(area: Rect, axis: usize, fraction: f32, gap: f32) -> (Rect, Rect) {
    let edge = area.min[axis] + (area.size()[axis] - gap) * fraction;
    let (mut first, mut rest) = (area, area);
    first.max[axis] = edge;
    rest.min[axis] = edge + gap;
    (first, rest)
}

fn bands(area: Rect, n: usize, lines: usize, gap: f32, vertical: bool) -> Vec<Rect> {
    if !vertical {
        return rows(area, n, lines, gap);
    }
    let transpose =
        |r: Rect| Rect::from_min_max(pos2(r.top(), r.left()), pos2(r.bottom(), r.right()));
    rows(transpose(area), n, lines, gap)
        .into_iter()
        .map(transpose)
        .collect()
}

fn mosaic(area: Rect, n: usize, gap: f32) -> Vec<Rect> {
    let lines = match n {
        2 => 1,
        3..=5 => 2,
        6..=DEFAULT_COUNT => 3,
        _ => (n as f32 / area.aspect_ratio()).sqrt().round() as usize,
    };
    let mut slots = Vec::with_capacity(n);
    for (i, row) in rows(area, lines, lines, gap).into_iter().enumerate() {
        let count = n / lines + usize::from(i < n % lines);
        if count == 1 {
            slots.push(row);
        } else {
            let hero = match count {
                2 => 0.64,
                3 => 0.49,
                _ => 1.8 / (count as f32 + 0.8),
            };
            if i % 2 == 0 {
                let (large, rest) = split(row, 0, hero, gap);
                slots.push(large);
                slots.extend(rows(rest, count - 1, 1, gap));
            } else {
                let (rest, large) = split(row, 0, 1. - hero, gap);
                slots.extend(rows(rest, count - 1, 1, gap));
                slots.push(large);
            }
        }
    }
    slots
}

fn centerpiece(area: Rect, n: usize, gap: f32) -> Vec<Rect> {
    let axis = usize::from(area.height() > area.width());
    if n == 2 {
        let (hero, mut side) = split(area, axis, 0.58, gap);
        let inset = side.size()[1 - axis] * 0.16;
        side.min[1 - axis] += inset;
        side.max[1 - axis] -= inset;
        return vec![hero, side];
    }
    let side = (area.size()[axis] - 2. * gap)
        * match n {
            2..=5 => 0.23,
            6..=DEFAULT_COUNT => 0.28,
            _ => 0.34,
        };
    let mut middle = area;
    middle.min[axis] += side + gap;
    middle.max[axis] -= side + gap;
    let mut slots = vec![middle];
    for (end, count) in [(false, n / 2), (true, (n - 1) / 2)] {
        let mut strip = area;
        if end {
            strip.min[axis] = middle.max[axis] + gap;
        } else {
            strip.max[axis] = middle.min[axis] - gap;
        }
        if n > DEFAULT_COUNT {
            slots.extend(balanced(strip, count, gap));
        } else {
            slots.extend(bands(strip, count, count, gap, axis == 1));
        }
    }
    slots
}

fn pinwheel(area: Rect, n: usize, gap: f32) -> Vec<Rect> {
    if n < 5 {
        let (top, rest) = split(area, 1, 0.39, gap);
        if n == 2 {
            return vec![top, rest];
        }
        let (left, right) = split(rest, 0, 0.61, gap);
        if n == 3 {
            return vec![top, right, left];
        }
        let (inner, bottom) = split(left, 1, 0.45, gap);
        return vec![top, right, bottom, inner];
    }
    let edge = (area.size() - Vec2::splat(2. * gap)) * 0.31;
    let center = area.shrink2(edge + Vec2::splat(gap));
    let arms = [
        Rect::from_min_max(area.min, pos2(center.right(), center.top() - gap)),
        Rect::from_min_max(
            pos2(center.right() + gap, area.top()),
            pos2(area.right(), center.bottom()),
        ),
        Rect::from_min_max(pos2(center.left(), center.bottom() + gap), area.max),
        Rect::from_min_max(
            pos2(area.left(), center.top()),
            pos2(center.left() - gap, area.bottom()),
        ),
    ];
    let mut slots = vec![center];
    for (i, arm) in arms.into_iter().enumerate() {
        let count = (n - 1) / 4 + usize::from(i < (n - 1) % 4);
        if n > DEFAULT_COUNT {
            slots.extend(balanced(arm, count, gap));
        } else {
            slots.extend(bands(arm, count, 1, gap, i % 2 == 1));
        }
    }
    slots
}

// Maximize the common diameter, then center incomplete rows independently.
fn circles(area: Rect, n: usize, gap: f32) -> Vec<Rect> {
    let diameter = |cols: usize| {
        let grid = vec2(cols as f32, n.div_ceil(cols) as f32);
        ((area.size() + Vec2::splat(gap)) / grid).min_elem() - gap
    };
    let cols = (1..=n)
        .max_by(|&a, &b| diameter(a).total_cmp(&diameter(b)))
        .unwrap();
    // Use a whole-pixel diameter so adjoining circles share an exact edge.
    let d = diameter(cols).floor();
    let lines = n.div_ceil(cols);
    (0..n)
        .map(|i| {
            let row = i / cols;
            let count = cols.min(n - row * cols);
            let offset = vec2(
                (i % cols) as f32 - (count - 1) as f32 * 0.5,
                row as f32 - (lines - 1) as f32 * 0.5,
            );
            let min = area.center() + offset * (d + gap) - Vec2::splat(d * 0.5);
            Rect::from_min_size(pos2(min.x.round(), min.y.round()), Vec2::splat(d))
        })
        .collect()
}
fn rounded(r: Rect) -> Rect {
    Rect::from_min_max(
        pos2(r.min.x.round(), r.min.y.round()),
        pos2(r.max.x.round(), r.max.y.round()),
    )
}

impl Plan {
    pub(super) fn size(&self) -> Vec2 {
        if let Some([w, h]) = self.canvas {
            return vec2(w as f32, h as f32);
        }
        let (w, h) = self.ratio;
        let step = self.long_edge / w.max(h);
        vec2((step * w) as f32, (step * h) as f32)
    }

    pub(super) fn scene(&self, template: Template) -> Scene {
        let n = self.frame_count();
        let large = n > DEFAULT_COUNT;
        let size = self.size();
        let short = size.min_elem();
        // Scale gutters with cell size. Keeping the old absolute width would
        // consume whole rows in dense layouts at maximum spacing.
        let density = (DEFAULT_COUNT as f32 / n as f32).sqrt().min(1.);
        let gap = self.spacing as f32 * short * 0.001 * density;
        let accent = self.theme.palette().1;
        let mut area =
            Rect::from_min_size(Pos2::ZERO, size).shrink(self.margin as f32 * short * 0.001);
        let mut scene = Scene::default();
        if self.theme == Theme::Space {
            art::space(&mut scene.art, size, self.background);
            area = area.shrink(short * 0.072);
        }
        if template == Template::Postcard {
            area = area.shrink(short * 0.035);
        }
        if !self.title.trim().is_empty() {
            let h = short * 0.096;
            scene.footer = Some(
                Rect::from_min_max(area.left_bottom() - vec2(0., h), area.right_bottom())
                    .shrink(h * 0.2),
            );
            area.max.y -= h;
        }
        // A single remaining photo fills the preview while the user adds more.
        if n == 1 && (template != Template::Custom || self.design.is_none()) {
            scene.slots.push(rounded(area));
            return scene;
        }
        scene.slots = match template {
            Template::Grid => balanced(area, n, gap),
            Template::Puzzle => balanced(area, n, 0.),
            Template::Magnets => art::fridge(
                &mut scene.mats,
                &mut scene.foreground,
                area,
                n,
                gap,
                self.background,
            ),
            Template::Clothesline => {
                art::clothesline(&mut scene.art, &mut scene.foreground, area, n, gap)
            }
            Template::Custom => self.design().slots(area, gap),
            Template::Daisy => art::daisies(&mut scene.art, area, n, gap),
            Template::Galaxy => art::galaxy(&mut scene.art, area, n, gap),
            Template::Heart | Template::Circle | Template::Diamond | Template::Hexagon => {
                let square =
                    Rect::from_center_size(area.center(), Vec2::splat(area.size().min_elem()));
                let cutout = shapes::Cutout {
                    template,
                    area: rounded(square),
                };
                scene.cutout = Some(cutout);
                cutout.slots(n, gap)
            }
            Template::Scattered => balanced(area, n, gap)
                .into_iter()
                .enumerate()
                .map(|(i, cell)| shapes::print_slot(cell, i))
                .collect(),
            Template::PhotoStrips => {
                let columns = ((n as f32 * area.aspect_ratio()).sqrt().round() as usize)
                    .clamp(1, n.div_ceil(2));
                let mut slots = Vec::with_capacity(n);
                for (i, strip) in rows(area, columns, 1, gap.max(short * 0.012 * density))
                    .into_iter()
                    .enumerate()
                {
                    let strip = strip.intersect(area);
                    let count = n / columns + usize::from(i < n % columns);
                    let pad = strip.width().min(strip.height() / count as f32) * 0.06;
                    let offset = if i % 2 == 0 { 0. } else { pad * 1.5 };
                    let mut card = strip.translate(vec2(0., offset));
                    card.max.y -= 2. * pad;
                    let shadow = card.translate(vec2(0., pad * 0.4));
                    scene
                        .mats
                        .push((shadow, self.background.map(|v| v.saturating_sub(36))));
                    scene.mats.push((card, [255, 253, 247]));
                    let mut inside = card.shrink(pad);
                    inside.max.y -= 1.5 * pad;
                    slots.extend(rows(inside, count, count, pad + gap * 0.4));
                }
                slots
            }
            Template::Mosaic => mosaic(area, n, gap),
            Template::Centerpiece => centerpiece(area, n, gap),
            Template::Pinwheel => pinwheel(area, n, gap),
            Template::Panorama | Template::Columns => {
                let vertical = template == Template::Columns;
                let lines = if large {
                    let aspect = if vertical {
                        area.aspect_ratio().recip()
                    } else {
                        area.aspect_ratio()
                    };
                    (n as f32 * 1.8 / aspect).sqrt().round() as usize
                } else {
                    n.min(4)
                };
                bands(area, n, lines, gap, vertical)
            }
            Template::Circles => circles(area, n, gap),
            Template::Arches => {
                let lines = (n as f32 / (area.aspect_ratio() * 1.6))
                    .sqrt()
                    .round()
                    .clamp(1., n as f32) as usize;
                rows(area, n, lines, gap)
            }
            Template::Spotlight => {
                let cut = area.left()
                    + area.width()
                        * (if large {
                            0.32
                        } else if n > 5 {
                            0.47
                        } else {
                            0.60
                        });
                let mut rest = area;
                rest.min.x = cut + gap * 0.5;
                area.max.x = cut - gap * 0.5;
                let mut slots = vec![area];
                slots.extend(balanced(rest, n - 1, gap));
                slots
            }
            Template::Postcard => {
                let cut = area.top()
                    + area.height()
                        * (if large {
                            0.36
                        } else if n > 5 {
                            0.52
                        } else {
                            0.66
                        });
                let mut rest = area;
                rest.min.y = cut + gap * 0.5;
                area.max.y = cut - gap * 0.5;
                let mut slots = vec![area];
                if large {
                    slots.extend(balanced(rest, n - 1, gap));
                } else {
                    slots.extend(rows(rest, n - 1, (n - 1).div_ceil(4), gap));
                }
                slots
            }
            Template::Filmstrip => {
                let rail = short * 0.045;
                scene.mats.push((area, [32, 32, 36]));
                let horizontal = area.aspect_ratio() > 1.;
                let span = if horizontal {
                    area.width()
                } else {
                    area.height()
                };
                let holes = (span / (rail * 1.25)).round() as usize;
                for i in 0..holes {
                    let along = (i as f32 + 0.5) * span / holes as f32;
                    for side in [0., 1.] {
                        let at = if horizontal {
                            vec2(along, rail * 0.5 + side * (area.height() - rail))
                        } else {
                            vec2(rail * 0.5 + side * (area.width() - rail), along)
                        };
                        scene.mats.push((
                            Rect::from_center_size(area.min + at, Vec2::splat(rail * 0.46)),
                            self.background,
                        ));
                    }
                }
                let inside = area.shrink2(if horizontal {
                    vec2(rail * 0.3, rail)
                } else {
                    vec2(rail, rail * 0.3)
                });
                let gap = gap.max(short * 0.008 * density);
                if large {
                    balanced(inside, n, gap)
                } else {
                    rows(
                        inside,
                        n,
                        if horizontal { n.div_ceil(4) } else { n.min(4) },
                        gap,
                    )
                }
            }
            Template::Scrapbook => {
                let mut slots = balanced(area, n, gap.max(short * 0.012 * density));
                for (i, slot) in slots.iter_mut().enumerate() {
                    let pad = slot.size().min_elem() * 0.048;
                    let card = slot
                        .shrink2(vec2(pad * 0.4, pad * 1.4))
                        .translate(vec2(0., if i % 2 == 0 { -pad * 0.65 } else { pad * 0.65 }));
                    scene.mats.push((
                        card.translate(vec2(0., pad * 0.32)),
                        self.background.map(|v| v.saturating_sub(30)),
                    ));
                    scene.mats.push((card, [255, 253, 247]));
                    scene.mats.push((
                        Rect::from_center_size(card.center_top(), vec2(pad * 5., pad * 0.85)),
                        accent,
                    ));
                    *slot = card.shrink(pad);
                    slot.max.y -= pad * 1.4;
                }
                slots
            }
        };
        for slot in &mut scene.slots {
            *slot = rounded(*slot);
        }
        if template == Template::Puzzle {
            scene.puzzle = super::puzzle::pieces(&scene.slots, self.spacing);
        }
        scene
    }

    // Decode one full-resolution photo at a time, even for a 400-photo wall.
    pub(super) fn render(&self) -> Result<RgbaImage, String> {
        if !(2..=self.limit()).contains(&self.photos.len()) {
            return Err(self.choose_hint().into());
        }
        if !self.frames_match() {
            return Err("Match frames to photos before export.".into());
        }
        let size = self.size();
        let paper = self.export_paper()?;
        let mut output = if let Some(pixels) = &paper {
            imageops::resize(
                pixels,
                size.x as u32,
                size.y as u32,
                imageops::FilterType::Triangle,
            )
        } else {
            RgbaImage::from_pixel(size.x as u32, size.y as u32, opaque(self.background))
        };
        let scene = self.scene(self.template);
        for oval in scene.art {
            oval.draw(&mut output);
        }
        for (rect, color) in scene.mats {
            let r = rounded(rect);
            for y in r.top() as u32..r.bottom() as u32 {
                for x in r.left() as u32..r.right() as u32 {
                    output[(x, y)] = opaque(color);
                }
            }
        }
        let look = self.look();
        let mut cached_text = None;
        for (i, slot) in scene.slots.into_iter().enumerate() {
            let Some(index) = self.photo_index(i) else {
                continue;
            };
            let photo = &self.photos[index];
            let frame = slot;
            let piece = scene.puzzle.get(i);
            let slot = piece.map_or(slot, |p| p.bounds);
            let source = decode::decode(&photo.path)?.pixels;
            let extent = vec2(source.width() as f32, source.height() as f32);
            let crop = photo.uv(extent, slot.size());
            let from = (extent * crop.min.to_vec2())
                .round()
                .min(extent - Vec2::splat(1.));
            let to = (extent * crop.max.to_vec2()).round().min(extent);
            let span = (to - from).max(Vec2::splat(1.));
            let view = source.view(from.x as u32, from.y as u32, span.x as u32, span.y as u32);
            let pixels = imageops::resize(
                &*view,
                slot.width() as u32,
                slot.height() as u32,
                imageops::FilterType::Lanczos3,
            );
            let mut pixels = if look == Default::default() {
                pixels
            } else {
                look.render_region(&pixels, crop)
            };
            if piece.is_none() {
                let tilted = self.template.tilted().then_some(i);
                let radii = if tilted.is_some() {
                    [0.; 2]
                } else {
                    self.template.radii(slot, self.corners)
                };
                photo
                    .style
                    .draw(&mut output, &mut pixels, slot, radii, tilted);
            }
            if photo.text.visible() {
                let key = photo.text.raster_key();
                if cached_text.as_ref().is_none_or(|(k, _)| k != &key) {
                    cached_text = Some((key, photo.text.image()?));
                }
                let (_, text) = cached_text.as_ref().unwrap();
                let area = super::text::area(frame, self.template, self.corners, scene.cutout);
                let rect = photo
                    .text
                    .placement(area, vec2(text.width() as f32, text.height() as f32));
                let label = imageops::resize(
                    text,
                    rect.width().round().max(1.) as u32,
                    rect.height().round().max(1.) as u32,
                    imageops::FilterType::Lanczos3,
                );
                super::text::overlay(
                    &mut pixels,
                    &label,
                    rect.translate(-slot.min.to_vec2()),
                    photo.text.radians(),
                );
            }
            if self.template.tilted() {
                shapes::stamp(&mut output, &pixels, slot, i);
            } else {
                if let Some(piece) = piece {
                    piece.mask(&mut pixels)?
                } else {
                    mask_corners(&mut pixels, self.template.radii(slot, self.corners));
                }
                imageops::overlay(&mut output, &pixels, slot.left() as i64, slot.top() as i64);
            }
        }
        for item in scene.foreground {
            item.draw(&mut output);
        }
        if let Some(cutout) = scene.cutout {
            cutout.mask(&mut output, |x, y| {
                paper
                    .as_ref()
                    .and_then(|p| {
                        imageops::sample_bilinear(
                            p,
                            (x as f32 + 0.5) / size.x,
                            (y as f32 + 0.5) / size.y,
                        )
                    })
                    .unwrap_or_else(|| opaque(self.background))
            });
        }
        if let Some(rect) = scene.footer {
            let color = paper.as_ref().map_or_else(
                || super::background::ink(self.background),
                super::background::caption_ink,
            );
            let caption = title_image(&self.title, self.theme, color)?;
            let text = image::DynamicImage::ImageRgba8(caption)
                .resize(
                    rect.width() as u32,
                    rect.height() as u32,
                    imageops::FilterType::Lanczos3,
                )
                .into_rgba8();
            imageops::overlay(
                &mut output,
                &text,
                (rect.center().x - text.width() as f32 * 0.5).round() as i64,
                (rect.center().y - text.height() as f32 * 0.5).round() as i64,
            );
        }
        if let Some(stamp) = &self.stamp {
            stamp.apply(&mut output);
        }
        Ok(output)
    }
    pub(super) fn save(&self, path: &Path) -> Result<(), String> {
        if !matches!(
            output::Format::from_path(path),
            Some(output::Format::Jpeg | output::Format::Png)
        ) {
            return Err("Choose a PNG or JPEG filename.".into());
        }
        if path.exists() {
            return Err("Choose a new filename.".into());
        }
        output::save_as(path, &self.render()?, 0., output::Size::Original, false)
    }
}

// Only visit the four corner squares. Pixel coverage smooths the boundary and
// multiplies, rather than replaces, the alpha of transparent source images.
fn mask_corners(image: &mut RgbaImage, radii: [f32; 2]) {
    let (width, height) = image.dimensions();
    for (bottom, radius) in radii.into_iter().enumerate() {
        for row in 0..radius.ceil() as u32 {
            let dy = radius - (row as f32 + 0.5);
            let y = if bottom == 0 { row } else { height - 1 - row };
            for col in 0..radius.ceil() as u32 {
                let dx = radius - (col as f32 + 0.5);
                let opacity = radius + 0.5 - (dx * dx + dy * dy).sqrt();
                if opacity >= 1. {
                    break;
                }
                for x in [col, width - 1 - col] {
                    let alpha = &mut image[(x, y)][3];
                    *alpha = (f32::from(*alpha) * opacity.max(0.)).round() as u8;
                }
            }
        }
    }
}

fn opaque([r, g, b]: [u8; 3]) -> Rgba<u8> {
    Rgba([r, g, b, 255])
}

impl Photo {
    pub(super) fn uv(&self, source: Vec2, slot: Vec2) -> Rect {
        let fit = (slot / source).max_elem() * self.zoom;
        let visible = (slot / (source * fit)).min(Vec2::splat(1.));
        Rect::from_min_size(
            ((Vec2::splat(1.) - visible) * self.focus).to_pos2(),
            visible,
        )
    }
    pub(super) fn pan(&mut self, source: Vec2, slot: Vec2, delta: Vec2) {
        let travel = source * (slot / source).max_elem() * self.zoom - slot;
        for axis in 0..2 {
            if travel[axis] > 0.5 {
                self.focus[axis] = (self.focus[axis] - delta[axis] / travel[axis]).clamp(0., 1.);
            }
        }
    }
}

pub(in crate::viewer) fn title_image(
    title: &str,
    theme: Theme,
    color: [u8; 3],
) -> Result<RgbaImage, String> {
    let safe = title
        .trim()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let family = if theme == Theme::Paper {
        "serif"
    } else {
        "sans-serif"
    };
    let weight = if theme == Theme::White {
        "normal"
    } else {
        "bold"
    };
    let [r, g, b] = color;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="6400" height="180"><text x="3200" y="120" text-anchor="middle" font-family="{family}" font-size="96" font-weight="{weight}" fill="rgb({r},{g},{b})">{safe}</text></svg>"#
    );
    let image = decode::decode_svg(svg.as_bytes())?;
    let mut left = image.width();
    let mut right = 0;
    for (x, _, pixel) in image.enumerate_pixels() {
        if pixel[3] != 0 {
            left = left.min(x);
            right = right.max(x + 1);
        }
    }
    if left >= right {
        return Err("Choose a different title.".into());
    }
    Ok(image.view(left, 0, right - left, image.height()).to_image())
}
