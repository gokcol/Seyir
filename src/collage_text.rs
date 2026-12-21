//! One editable text block per photo. The preview and exporter use the
//! same transparent lettering and the same placement inside the cut line.
use super::*;
use egui::{Pos2, emath::Rot2, pos2};
use image::{GenericImageView, Pixel, Rgba, RgbaImage, imageops};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) enum Style {
    Plain,
    #[default]
    Shadow,
    Outline,
    Banner,
    Arch,
    Wave,
    Blow,
    Explode,
}

impl Style {
    const CHOICES: [(Self, &'static str); 8] = [
        (Self::Plain, "Plain"),
        (Self::Shadow, "Shadow"),
        (Self::Outline, "Outline"),
        (Self::Banner, "Banner"),
        (Self::Arch, "Arch"),
        (Self::Wave, "Wave"),
        (Self::Blow, "Blow"),
        (Self::Explode, "Explode"),
    ];
}

#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub(in crate::viewer) struct Lettering {
    pub words: String,
    font: String,
    color: [u8; 3],
    accent: [u8; 3],
    style: Style,
    bold: bool,
    italic: bool,
    underline: bool,
    pub(super) angle: i16,
    pub(super) size: u8,
    anchor: u8,
    // Centre in ten-thousandths of the usable frame. Older projects and
    // the nine alignment buttons use the anchor alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    center: Option<[u16; 2]>,
}

impl Default for Lettering {
    fn default() -> Self {
        Self {
            words: String::new(),
            font: "Arial".into(),
            color: [255, 255, 255],
            accent: [25, 31, 52],
            style: Style::Shadow,
            bold: true,
            italic: false,
            underline: false,
            angle: 0,
            size: 72,
            anchor: 7,
            center: None,
        }
    }
}

fn families() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut list: Vec<_> = decode::svg_fonts()
            .faces()
            .filter_map(|face| face.families.first())
            .map(|(name, _)| name.clone())
            .filter(|name| {
                !name.starts_with('.') && name.len() <= 160 && !name.chars().any(char::is_control)
            })
            .collect();
        list.sort_unstable_by_key(|s| s.to_lowercase());
        list.dedup();
        list
    })
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

impl Lettering {
    fn limit_lines(&mut self) {
        let mut lines = 1;
        self.words.retain(|c| {
            if c == '\n' {
                lines += 1;
                lines <= 3
            } else {
                !c.is_control()
            }
        });
    }
    fn font_picker(&mut self, ui: &mut Ui, width: f32) {
        egui::ComboBox::from_id_salt("collage-font")
            .width(width)
            .truncate()
            .selected_text(&self.font)
            .show_ui(ui, |ui| {
                for name in families() {
                    if ui.selectable_label(self.font == *name, name).clicked() {
                        self.font = name.clone();
                    }
                }
            })
            .response
            .on_hover_text(tr("Font"));
    }
    fn format_controls(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (active, key, text) in [
                (&mut self.bold, "Bold", egui::RichText::new("B").strong()),
                (
                    &mut self.italic,
                    "Italic",
                    egui::RichText::new("I").italics(),
                ),
                (
                    &mut self.underline,
                    "Underline",
                    egui::RichText::new("U").underline(),
                ),
            ] {
                if ui
                    .add_sized([25., 24.], egui::Button::selectable(*active, text))
                    .on_hover_text(tr(key))
                    .clicked()
                {
                    *active = !*active;
                }
            }
            ui.color_edit_button_srgb(&mut self.color)
                .on_hover_text(tr("Text color"));
            ui.color_edit_button_srgb(&mut self.accent)
                .on_hover_text(tr("Effect color"));
        });
    }

    pub(in crate::viewer) fn area_controls(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 4.);
            ui.add(
                egui::TextEdit::multiline(&mut self.words)
                    .desired_width(172.)
                    .desired_rows(1)
                    .char_limit(96)
                    .hint_text(tr("Caption or slogan")),
            );
            self.limit_lines();
            self.font_picker(ui, 128.);
            self.format_controls(ui);
            let label = Style::CHOICES
                .iter()
                .find(|(s, _)| *s == self.style)
                .unwrap()
                .1;
            egui::ComboBox::from_id_salt("area-text-effect")
                .width(105.)
                .truncate()
                .selected_text(tr(label))
                .show_ui(ui, |ui| {
                    for (style, key) in Style::CHOICES {
                        ui.selectable_value(&mut self.style, style, tr(key));
                    }
                });
        });
    }

    fn copy_style(&mut self, style: &Self) {
        *self = Self {
            words: std::mem::take(&mut self.words),
            anchor: self.anchor,
            center: self.center,
            angle: self.angle,
            ..style.clone()
        };
    }
    pub(super) fn valid(&self) -> bool {
        self.words.chars().count() <= 96
            && self.words.split('\n').count() <= 3
            && !self.words.chars().any(|c| c.is_control() && c != '\n')
            && self.font.len() <= 160
            && !self.font.chars().any(char::is_control)
            && self.anchor < 9
            && self
                .center
                .is_none_or(|p| p.into_iter().all(|v| v <= 10_000))
            && (-180..=180).contains(&self.angle)
            && (10..=100).contains(&self.size)
    }

    pub(super) fn raster_key(&self) -> Self {
        Self {
            anchor: 0,
            center: None,
            angle: 0,
            size: 100,
            ..self.clone()
        }
    }
    pub(in crate::viewer) fn visible(&self) -> bool {
        !self.words.trim().is_empty()
    }

    pub(in crate::viewer) fn image(&self) -> Result<RgbaImage, String> {
        if !self.valid() || !self.visible() {
            return Err("Choose a different title.".into());
        }
        let family = escape(&self.font);
        let lines = self.words.trim().split('\n').collect::<Vec<_>>();
        let width = 320 + lines.iter().map(|s| s.chars().count()).max().unwrap_or(1) * 128;
        let height = lines.len() * 160 + 64;
        let weight = if self.bold { "bold" } else { "normal" };
        let italic = if self.italic { "italic" } else { "normal" };
        let underline = if self.underline { "underline" } else { "none" };
        let [r, g, b] = self.color;
        let [ar, ag, ab] = self.accent;
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><g font-family="{family}, sans-serif" text-anchor="middle" font-size="112" font-weight="{weight}" font-style="{italic}" text-decoration="{underline}" fill="rgb({r},{g},{b})">"#
        );
        for (i, line) in lines.iter().enumerate() {
            let x = width / 2;
            let y = 145 + i * 160;
            let s = escape(line);
            let accent = format!("rgb({ar},{ag},{ab})");
            if self.style == Style::Shadow {
                svg.push_str(&format!(
                    r#"<text x="{}" y="{}" fill="{accent}" opacity=".8">{s}</text>"#,
                    x + 6,
                    y + 8
                ));
            }
            let stroke = if matches!(
                self.style,
                Style::Outline | Style::Blow | Style::Arch | Style::Wave
            ) {
                format!(
                    r#" stroke="{accent}" stroke-width="8" stroke-linejoin="round" paint-order="stroke fill""#
                )
            } else {
                String::new()
            };
            svg.push_str(&format!(r#"<text x="{x}" y="{y}"{stroke}>{s}</text>"#));
        }
        svg.push_str("</g></svg>");
        let raw = decode::decode_svg(svg.as_bytes())?;
        let (mut l, mut t, mut r, mut b) = (raw.width(), raw.height(), 0, 0);
        for (x, y, _) in raw.enumerate_pixels().filter(|(_, _, p)| p[3] != 0) {
            l = l.min(x);
            t = t.min(y);
            r = r.max(x + 1);
            b = b.max(y + 1);
        }
        if l >= r {
            return Err("Choose a different title.".into());
        }
        let ink = raw.view(l, t, r - l, b - t).to_image();
        let mut image = match self.style {
            Style::Banner | Style::Explode => {
                let burst = self.style == Style::Explode;
                let (w, h) = ink.dimensions();
                let (dx, dy) = if burst {
                    (w / 3 + 14, h / 2 + 10)
                } else {
                    (24, 16)
                };
                let mut plate = RgbaImage::new(w + 2 * dx, h + 2 * dy);
                let half = vec2(plate.width() as f32, plate.height() as f32) * 0.5;
                for (x, y, p) in plate.enumerate_pixels_mut() {
                    let v = vec2(x as f32 + 0.5, y as f32 + 0.5) - half;
                    let inside = if burst {
                        let q = v / half;
                        let phase = (q.angle() * 9. / std::f32::consts::PI).rem_euclid(1.);
                        let radius = 0.80 + 0.4 * (phase - 0.5).abs();
                        q.x.powi(4) + q.y.powi(4) < radius.powi(4)
                    } else {
                        (v.abs() - half + Vec2::splat(20.))
                            .max(Vec2::ZERO)
                            .length_sq()
                            <= 400.
                    };
                    if inside {
                        *p = Rgba([ar, ag, ab, if burst { 255 } else { 205 }]);
                    }
                }
                imageops::overlay(&mut plate, &ink, dx.into(), dy.into());
                plate
            }
            _ => ink,
        };
        if matches!(self.style, Style::Blow | Style::Arch | Style::Wave) {
            if image.width().max(image.height()) > 1600 {
                image = super::super::scaled(&image, 1600)
            }
            image = self.transform(&image);
        }
        Ok(image)
    }

    fn transform(&self, image: &RgbaImage) -> RgbaImage {
        let source = vec2(image.width() as f32, image.height() as f32);
        let mut size = source;
        size.y *= match self.style {
            Style::Blow => 1.65,
            Style::Arch | Style::Wave => 1.6,
            _ => 1.,
        };
        let mut out = RgbaImage::new(size.x.ceil() as u32 + 2, size.y.ceil() as u32 + 2);
        let center = vec2(out.width() as f32, out.height() as f32) * 0.5;
        for (x, y, p) in out.enumerate_pixels_mut() {
            let mut v = vec2(x as f32 + 0.5, y as f32 + 0.5) - center;
            let f = 2. * v.x / source.x;
            if f.abs() > 1. {
                continue;
            }
            match self.style {
                Style::Blow => v.y /= 0.78 + 0.87 * (1. - f * f),
                Style::Arch => v.y -= (f * f - 0.5) * 0.58 * source.y,
                Style::Wave => v.y -= (f * std::f32::consts::PI).sin() * source.y * 0.28,
                _ => {}
            }
            let q = v + (source - Vec2::splat(1.)) * 0.5;
            if let Some(sample) = imageops::interpolate_bilinear(image, q.x, q.y) {
                *p = sample
            }
        }
        out
    }

    pub(super) fn place_center(&mut self, area: Rect, texture: Vec2, center: Pos2) {
        let half = self.extent(area, texture).1 * 0.5;
        let travel = (area.size() * 0.5 - half).max(Vec2::ZERO);
        let offset = (center - area.center()).clamp(-travel, travel);
        let fraction = Vec2::splat(0.5) + offset / area.size();
        self.center = Some([fraction.x, fraction.y].map(|v| (v * 10_000.).round() as u16));
    }

    // Fit the rotated footprint, while keeping a tight, oriented box for
    // the text itself. The size field remains a percentage of maximum fit.
    fn extent(&self, area: Rect, texture: Vec2) -> (Vec2, Vec2) {
        let rotated = footprint(texture, self.radians());
        let scale = (area.size() / rotated).min_elem() * self.size as f32 * 0.01;
        (texture * scale, rotated * scale)
    }

    pub(super) fn radians(&self) -> f32 {
        (self.angle as f32).to_radians()
    }

    pub(super) fn placement(&self, area: Rect, texture: Vec2) -> Rect {
        let (size, outer) = self.extent(area, texture);
        let travel = (area.size() - outer).max(Vec2::ZERO);
        let offset = if let Some([x, y]) = self.center {
            let v = vec2(x as f32, y as f32) / 10_000. - Vec2::splat(0.5);
            (v * area.size()).clamp(-travel * 0.5, travel * 0.5)
        } else {
            let anchor = vec2((self.anchor % 3) as f32, (self.anchor / 3) as f32) * 0.5;
            travel * (anchor - Vec2::splat(0.5))
        };
        Rect::from_center_size(area.center() + offset, size)
    }
}

pub(super) fn footprint(size: Vec2, radians: f32) -> Vec2 {
    size * radians.cos().abs() + vec2(size.y, size.x) * radians.sin().abs()
}

// The label has already been resized with Lanczos. Rotate it around its
// centre inside the photo before the template applies masks or print tilt.
pub(super) fn overlay(pixels: &mut RgbaImage, label: &RgbaImage, rect: Rect, angle: f32) {
    if angle == 0. {
        imageops::overlay(
            pixels,
            label,
            rect.left().round() as i64,
            rect.top().round() as i64,
        );
        return;
    }
    let inverse = Rot2::from_angle(-angle);
    let size = vec2(label.width() as f32, label.height() as f32);
    let bounds = Rect::from_center_size(rect.center(), footprint(size, angle));
    for y in bounds.top() as u32..(bounds.bottom().ceil() as u32).min(pixels.height()) {
        for x in bounds.left() as u32..(bounds.right().ceil() as u32).min(pixels.width()) {
            let v = inverse * (pos2(x as f32 + 0.5, y as f32 + 0.5) - rect.center()) + size * 0.5;
            if v.x >= 0. && v.y >= 0. && v.x < size.x && v.y < size.y {
                let q = (v - Vec2::splat(0.5)).clamp(Vec2::ZERO, size - Vec2::splat(1.));
                if let Some(ink) = imageops::interpolate_bilinear(label, q.x, q.y) {
                    pixels[(x, y)].blend(&ink);
                }
            }
        }
    }
}

// Find a safe inset inside the silhouette, even on the outer lobes of a heart.
pub(super) fn area(
    slot: Rect,
    template: Template,
    corners: u32,
    mask: Option<shapes::Cutout>,
) -> Rect {
    let short = slot.size().min_elem();
    let inset = if template == Template::Puzzle {
        0.22 * short
    } else {
        template.radii(slot, corners)[0] * 0.30 + short * 0.04
    };
    let frame = slot.shrink(inset);
    let Some(mask) = mask else { return frame };
    let mut best = Rect::NOTHING;
    for y in 1..=7 {
        for x in 1..=7 {
            let center = frame.min + frame.size() * vec2(x as f32, y as f32) / 8.;
            for step in (1..=8).rev() {
                let r = Rect::from_center_size(center, frame.size() * (step as f32 / 8.));
                if best.is_positive() && best.area() >= r.area() {
                    break;
                }
                if frame.expand(0.001).contains_rect(r)
                    && [
                        r.left_top(),
                        r.center_top(),
                        r.right_top(),
                        r.left_bottom(),
                        r.right_bottom(),
                        pos2(mask.area.center().x.clamp(r.left(), r.right()), r.top()),
                    ]
                    .into_iter()
                    .all(|p| mask.contains(p))
                {
                    best = r;
                    break;
                }
            }
        }
    }
    if best.is_positive() { best } else { frame }
}

impl Editor {
    pub(super) fn text_controls(&mut self, ui: &mut Ui) {
        let Some(photo) = self.plan.photos.get(self.selected) else {
            return;
        };
        let mut label = photo.text.clone();
        let count = (0..self.plan.photos.len())
            .filter(|&i| self.marked(i))
            .count();
        let button = ActionButton::row(Glyph::Text, tr("Frame text")).toggle(self.text_open);
        if ui.add(button).clicked() {
            self.text_open ^= true;
            self.gallery = false;
            self.reframing = false;
        }
        if !self.text_open {
            return;
        }
        let before = label.clone();
        let mut apply = false;
        let mut clear = false;
        egui::Frame::group(ui.style())
            .corner_radius(8)
            .inner_margin(7)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(4., 5.);
                ui.add(
                    egui::TextEdit::multiline(&mut label.words)
                        .id_salt(("photo-caption", self.selected))
                        .desired_width(ui.available_width())
                        .desired_rows(2)
                        .char_limit(96)
                        .hint_text(tr("Caption or slogan")),
                );
                label.limit_lines();
                label.font_picker(ui, ui.available_width());
                label.format_controls(ui);
                let width = (ui.available_width() - 4.) * 0.5;
                for pair in Style::CHOICES.chunks(2) {
                    ui.horizontal(|ui| {
                        for &(style, key) in pair {
                            let text = tr(key);
                            let font = theme::caption_size(ui, text, 12., width - 10.);
                            if ui
                                .add_sized(
                                    [width, 24.],
                                    egui::Button::selectable(
                                        label.style == style,
                                        egui::RichText::new(text).size(font),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(text)
                                .clicked()
                            {
                                label.style = style;
                            }
                        }
                    });
                }
                ui.horizontal(|ui| {
                    ui.label(tr("Text size"));
                    ui.add(
                        egui::DragValue::new(&mut label.size)
                            .range(10..=100)
                            .suffix("%"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Rotation"));
                    ui.add(
                        egui::DragValue::new(&mut label.angle)
                            .range(-180..=180)
                            .suffix("°"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(88.);
                        for row in 0..3 {
                            ui.horizontal(|ui| {
                                for col in 0..3 {
                                    let index = row * 3 + col;
                                    let active = label.center.is_none() && label.anchor == index;
                                    let r = ui.add_sized(
                                        [25., 20.],
                                        egui::Button::selectable(
                                            active,
                                            if active { "●" } else { "·" },
                                        ),
                                    );
                                    if r.on_hover_text(tr("Text position")).clicked() {
                                        label.center = None;
                                        label.anchor = index;
                                    }
                                }
                            });
                        }
                    });
                    ui.vertical_centered(|ui| {
                        if ui
                            .add(ActionButton::new(Glyph::Refresh, "Reset").compact(true))
                            .on_hover_text(tr("Reset"))
                            .clicked()
                        {
                            label = Lettering {
                                words: label.words.clone(),
                                ..Default::default()
                            };
                        }
                        if ui
                            .add(ActionButton::new(Glyph::Trash, "Remove text").compact(true))
                            .on_hover_text(tr("Remove text"))
                            .clicked()
                        {
                            label = Lettering::default();
                            clear = true;
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            label.visible(),
                            ActionButton::new(Glyph::Copy, tr("Copy style")),
                        )
                        .clicked()
                    {
                        self.extras.style = Some(label.clone());
                    }
                    if ui
                        .add_enabled(
                            self.extras.style.is_some(),
                            ActionButton::new(Glyph::Paste, tr("Paste style")),
                        )
                        .clicked()
                        && let Some(style) = &self.extras.style
                    {
                        label.copy_style(style);
                    }
                });
                if count > 1 {
                    ui.label(format!("{} · {count}", tr("Frame text")));
                    apply = ui
                        .add_enabled(
                            label.visible(),
                            ActionButton::row(Glyph::Copy, tr("Apply to selection")),
                        )
                        .clicked();
                }
                if ui
                    .add(ActionButton::row(Glyph::Check, tr("Done")))
                    .clicked()
                {
                    self.text_open = false;
                }
            });
        if before != label || apply || clear {
            for i in 0..self.plan.photos.len() {
                if self.marked(i) {
                    let current = &mut self.plan.photos[i].text;
                    // Style-only changes preserve each photo's own wording.
                    let keep = !apply && !clear && before.words == label.words;
                    let mut next = label.clone();
                    if keep && before.center == label.center && before.anchor == label.anchor {
                        next.center = current.center;
                        next.anchor = current.anchor;
                    }
                    if keep && before.angle == label.angle {
                        next.angle = current.angle;
                    }
                    if keep {
                        next.words.clone_from(&current.words)
                    }
                    *current = next;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn free_placement_matches_export_at_all_edges_and_loads_old_anchors() {
        let legacy = serde_json::to_value(Lettering::default()).unwrap();
        assert!(legacy.get("center").is_none());
        let mut label: Lettering = serde_json::from_value(legacy).unwrap();
        let frame = Rect::from_min_max(pos2(10., 10.), pos2(310., 210.));
        let source = vec2(180., 56.);
        let original = label.placement(frame, source);
        assert!((original.center().x - frame.center().x).abs() < 0.01);
        assert!((original.bottom() - frame.bottom()).abs() < 0.01);
        for angle in [-180, -90, -37, 0, 45, 90, 167] {
            label.angle = angle;
            for center in [
                frame.left_top(),
                frame.right_top(),
                frame.left_bottom(),
                frame.right_bottom(),
                pos2(183., 121.),
            ] {
                label.place_center(frame, source, center);
                let rect = label.placement(frame, source);
                let expected =
                    Rect::from_center_size(rect.center(), footprint(rect.size(), label.radians()));
                assert!(frame.expand(0.001).contains_rect(expected));
                let ink = RgbaImage::from_pixel(
                    rect.width().round() as u32,
                    rect.height().round() as u32,
                    Rgba([255; 4]),
                );
                let mut image = RgbaImage::new(320, 220);
                overlay(&mut image, &ink, rect, label.radians());
                let mut drawn = Rect::NOTHING;
                for (x, y, pixel) in image.enumerate_pixels() {
                    if pixel[3] > 0 {
                        drawn.extend_with(pos2(x as f32 + 0.5, y as f32 + 0.5));
                    }
                }
                assert!(
                    expected.expand(1.).contains_rect(drawn),
                    "{angle} {drawn:?}"
                );
                assert!(
                    drawn.expand(2.).contains_rect(expected),
                    "{angle} {drawn:?}"
                );
            }
        }
        label.center = Some([10_001, 0]);
        assert!(!label.valid());
    }

    #[test]
    fn styled_labels_are_distinct_and_stay_inside_the_frame() {
        let mut images = std::collections::HashSet::new();
        for (style, name) in Style::CHOICES {
            let sample = Lettering {
                words: "Go & <fly>!".into(),
                style,
                angle: -17,
                italic: true,
                underline: true,
                ..Default::default()
            };
            let pixels = sample.image().unwrap();
            assert!(pixels.pixels().any(|p| p[3] > 128), "{name}");
            assert!(images.insert(crc32fast::hash(pixels.as_raw())), "{name}");
            let area = Rect::from_min_size(pos2(7., 13.), vec2(132., 220.));
            let r = sample.placement(area, vec2(pixels.width() as f32, pixels.height() as f32));
            let bounds = Rect::from_center_size(r.center(), footprint(r.size(), sample.radians()));
            // Reconstructing a rotated box from its corners incurs subpixel round-off.
            assert!(
                area.expand(0.001).contains_rect(bounds),
                "{name} {bounds:?}"
            );
        }
        let mut invalid = Lettering {
            anchor: 9,
            ..Default::default()
        };
        assert!(!invalid.valid());
        invalid.anchor = 4;
        invalid.words = "x".repeat(97);
        assert!(!invalid.valid());
    }
}
