//! Parametric adjustments. The same functions render previews, projects and exports.
use super::*;
use egui::{Sense, Stroke, Ui, vec2};

impl Mode {
    pub(super) fn brush(self) -> bool {
        matches!(self, Self::Heal | Self::DodgeBurn)
    }
    pub(super) fn creative(self) -> bool {
        matches!(
            self,
            Self::Hsl
                | Self::Grade
                | Self::Balance
                | Self::Dust
                | Self::Smooth
                | Self::Motion
                | Self::RedEye
                | Self::Duotone
                | Self::Invert
                | Self::Noise
        )
    }
    pub(super) fn supports_range(self) -> bool {
        self.stackable() && !matches!(self, Self::Pop | Self::Spotlight | Self::Stamp)
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Details {
    hsl: [[i16; 3]; 8],
    wheels: [[i16; 2]; 3],
    pub(super) angle: i16,
    pub(super) burn: bool,
}

impl Details {
    pub(super) fn neutral(&self) -> bool {
        *self == Self::default()
    }
    pub(super) fn valid(&self) -> bool {
        (-180..=180).contains(&self.angle)
            && self.hsl.iter().all(|[h, s, l]| {
                (-180..=180).contains(h) && (-100..=100).contains(s) && (-100..=100).contains(l)
            })
            && self
                .wheels
                .iter()
                .flatten()
                .all(|v| (-100..=100).contains(v))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Range {
    pub(super) sample: Option<[u8; 3]>,
    tolerance: u8,
    low: u8,
    high: u8,
}

impl Default for Range {
    fn default() -> Self {
        Self {
            sample: None,
            tolerance: 25,
            low: 0,
            high: 100,
        }
    }
}

impl Range {
    pub(super) fn off(&self) -> bool {
        self.low == 0 && self.high == 100 && self.sample.is_none()
    }
    pub(super) fn valid(&self) -> bool {
        self.tolerance <= 100 && self.high <= 100 && self.low <= self.high
    }
    fn weight(&self, rgb: [f32; 3]) -> f32 {
        let light = luminance(rgb) / 2.55;
        let distance = (self.low as f32 - light).max(light - self.high as f32);
        let tone = (1. - distance / 6.).clamp(0., 1.);
        let Some(color) = self.sample else {
            return tone;
        };
        let error = (0..3)
            .map(|i| (rgb[i] - color[i] as f32).powi(2))
            .sum::<f32>()
            .sqrt();
        if error == 0. {
            return tone;
        }
        let limit = self.tolerance as f32 * 2.55 * 3_f32.sqrt();
        tone * ((1. - error / limit.max(0.01)) * 4.).clamp(0., 1.)
    }
    pub(super) fn controls(&mut self, ui: &mut Ui, sampling: &mut bool, picking: &mut bool) {
        let name = tr("Range mask");
        let label = if self.off() {
            name.to_string()
        } else {
            format!("{name}  •")
        };
        egui::CollapsingHeader::new(label)
            .id_salt("range-mask")
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(ActionButton::new(Glyph::ReplaceColor, "Pick Color").toggle(*sampling))
                        .clicked()
                    {
                        *sampling = !*sampling;
                        *picking = *sampling;
                    }
                    if let Some(color) = &mut self.sample {
                        theme::color_picker(ui, color);
                        if ui
                            .add(ActionButton::new(Glyph::Close, "Remove").compact(true))
                            .clicked()
                        {
                            self.sample = None;
                        }
                    }
                });
                if self.sample.is_some() {
                    track(ui, "Tolerance", &mut self.tolerance, 0..=100, "%");
                }
                ui.label(tr("Luminosity"));
                ui.horizontal_wrapped(|ui| {
                    for (label, lo, hi) in [
                        ("Shadows", 0, 35),
                        ("Midtones", 30, 70),
                        ("Highlights", 65, 100),
                        ("All", 0, 100),
                    ] {
                        if ui
                            .selectable_label((self.low, self.high) == (lo, hi), tr(label))
                            .clicked()
                        {
                            self.low = lo;
                            self.high = hi;
                        }
                    }
                });
                track(ui, "Min", &mut self.low, 0..=self.high, "%");
                track(ui, "Max", &mut self.high, self.low..=100, "%");
                if ui.button(tr("Reset")).clicked() {
                    *self = Self::default();
                    *sampling = false;
                    *picking = false;
                }
            });
    }
}

impl Coverage {
    // Read the input to this step once, before it can modify pixels used by the mask.
    pub(super) fn restrict(&self, frame: &Placement, image: &RgbaImage, range: Range) -> Self {
        let [x, y, w, h] = frame.bounds;
        let Some(mut mask) = resvg::tiny_skia::Mask::new(w, h) else {
            return Self::Empty;
        };
        for (j, line) in mask.data_mut().chunks_exact_mut(w as usize).enumerate() {
            for (i, m) in line.iter_mut().enumerate() {
                let (i, j) = (i as u32, j as u32);
                let [r, g, b, a] = image[(x + i, y + j)].0;
                if a != 0 {
                    *m = (self.at(i, j) as f32 * range.weight([r, g, b].map(f32::from))).round()
                        as u8;
                }
            }
        }
        Self::Path { w, mask }
    }
}

const BANDS: [(f32, &str); 8] = [
    (0., "Red"),
    (30., "Orange"),
    (60., "Yellow"),
    (120., "Green"),
    (180., "Aqua"),
    (240., "Blue"),
    (270., "Purple"),
    (315., "Magenta"),
];

fn hue_rgb(hue: f32) -> [f32; 3] {
    let h = hue.rem_euclid(360.) / 60.;
    let x = 1. - (h.rem_euclid(2.) - 1.).abs();
    match h as u8 {
        0 => [1., x, 0.],
        1 => [x, 1., 0.],
        2 => [0., 1., x],
        3 => [0., x, 1.],
        4 => [x, 0., 1.],
        _ => [1., 0., x],
    }
}

impl Details {
    fn selective(&self, rgb: [f32; 3]) -> [f32; 3] {
        let [r, g, b] = rgb;
        let hi = r.max(g).max(b);
        let lo = r.min(g).min(b);
        let span = hi - lo;
        if span == 0. {
            return rgb;
        }
        let hue = (60.
            * if hi == r {
                (g - b) / span
            } else if hi == g {
                2. + (b - r) / span
            } else {
                4. + (r - g) / span
            })
        .rem_euclid(360.);
        let index = BANDS.iter().rposition(|&(h, _)| h <= hue).unwrap_or(0);
        let next = (index + 1) % 8;
        let left = BANDS[index].0;
        let right = if next == 0 { 360. } else { BANDS[next].0 };
        let t = (hue - left) / (right - left);
        let t = t * t * (3. - 2. * t);
        let [dh, ds, dl]: [f32; 3] = std::array::from_fn(|c| {
            self.hsl[index][c] as f32 * (1. - t) + self.hsl[next][c] as f32 * t
        });
        if [dh, ds, dl] == [0.; 3] {
            return rgb;
        }
        let l = (hi + lo) / 510.;
        let sat = span / (255. * (1. - (2. * l - 1.).abs())).max(0.001);
        let sat = (sat * (1. + ds / 100.)).clamp(0., 1.);
        let l = (l + dl * 0.005 * (span / 20.).min(1.)).clamp(0., 1.);
        let chroma = (1. - (2. * l - 1.).abs()) * sat;
        hue_rgb(hue + dh).map(|v| 255. * (l + chroma * (v - 0.5)))
    }

    fn offsets(&self) -> [[f32; 3]; 3] {
        self.wheels.map(|[x, y]| {
            let v = vec2(x as f32, y as f32);
            let color = hue_rgb(v.angle().to_degrees());
            let l = luminance(color);
            color.map(|c| (c - l) * v.length().min(100.) * 1.45)
        })
    }
}

impl Settings {
    pub(super) fn apply_creative(&self, image: &mut RgbaImage, frame: &Placement, mask: &Coverage) {
        let [x, y, w, h] = frame.bounds;
        let amount = self.strength as f32 / 100.;
        let offsets = self.detail.offsets();
        let neutral = self.from.unwrap_or([128; 3]).map(f32::from);
        let gain = neutral.map(|v| (luminance(neutral).max(1.) / v.max(1.)).clamp(0.25, 4.));
        let span = image.width().min(image.height()) as f32;
        let reach = match self.mode {
            Mode::Smooth | Mode::Noise => (span / 480.).round().clamp(1., 8.) as u32,
            Mode::Dust => (span / 1400.).round().clamp(1., 4.) as u32,
            Mode::Motion => (span * 0.045 * amount).ceil().clamp(1., 96.) as u32,
            _ => 0,
        };
        let (sin, cos) = (self.detail.angle as f32).to_radians().sin_cos();
        let samples = (reach as i32).min(24);
        let offsets_motion: Vec<(i32, i32)> = if self.mode == Mode::Motion {
            (-samples..=samples)
                .map(|step| {
                    let t = step as f32 * reach as f32 / samples as f32;
                    ((cos * t).round() as i32, (sin * t).round() as i32)
                })
                .collect()
        } else {
            vec![]
        };
        // Copy only the neighbourhood around the selected patch for spatial filters.
        let (left, top) = (x.saturating_sub(reach), y.saturating_sub(reach));
        let patch = (reach > 0).then(|| {
            imageops::crop_imm(
                image,
                left,
                top,
                (x + w + reach).min(image.width()) - left,
                (y + h + reach).min(image.height()) - top,
            )
            .to_image()
        });
        for j in 0..h {
            for i in 0..w {
                let weight = self.weight(mask.at(i, j));
                let pixel = &mut image[(x + i, y + j)];
                if weight == 0 || pixel[3] == 0 {
                    continue;
                }
                let old = *pixel;
                let rgb = [old[0], old[1], old[2]].map(f32::from);
                let l = luminance(rgb) / 255.;
                let mix = |target: [f32; 3], a: f32| {
                    std::array::from_fn(|k| rgb[k] + a * (target[k] - rgb[k]))
                };
                let result = match self.mode {
                    Mode::Invert => rgb.map(|v| 255. - v),
                    Mode::Duotone => std::array::from_fn(|k| {
                        self.fill[k] as f32 * (1. - l) + self.target[k] as f32 * l
                    }),
                    Mode::Balance => {
                        std::array::from_fn(|k| rgb[k] * (1. + (gain[k] - 1.) * amount * 2.))
                    }
                    Mode::Hsl => self.detail.selective(rgb),
                    Mode::Grade => std::array::from_fn(|k| {
                        rgb[k]
                            + offsets[0][k] * (1. - l).powi(2)
                            + offsets[1][k] * 2. * l * (1. - l)
                            + offsets[2][k] * l * l
                    }),
                    Mode::RedEye => {
                        let [r, g, b] = rgb;
                        // A red reflex has little green or blue relative to red. Protect warm skin tones.
                        let excess = (r - g.max(b) * 1.65 - 18.).max(0.);
                        let target = (g + b) * 0.5;
                        mix([target, g, b], (excess / 40.).min(1.) * amount)
                    }
                    _ => {
                        let Some(patch) = &patch else { continue };
                        let local = ((x + i - left) as i32, (y + j - top) as i32);
                        let sample = |dx: i32, dy: i32| {
                            let p = patch
                                .get_pixel_checked((local.0 + dx) as u32, (local.1 + dy) as u32)?;
                            (p[3] > 0).then(|| [p[0], p[1], p[2]].map(f32::from))
                        };
                        if self.mode == Mode::Motion {
                            let mut sum = [0.; 3];
                            let mut n = 0.;
                            for &(dx, dy) in &offsets_motion {
                                if let Some(col) = sample(dx, dy) {
                                    for k in 0..3 {
                                        sum[k] += col[k];
                                    }
                                    n += 1.;
                                }
                            }
                            sum.map(|v| v / n)
                        } else if self.mode == Mode::Dust {
                            // Require agreement across opposing neighbours. Reject edges.
                            let d = reach as i32;
                            let mut candidates = [[0.; 3]; 4];
                            let mut n = 0;
                            for (a, b) in [(d, 0), (0, d), (d, d), (-d, d)] {
                                if let (Some(p), Some(q)) = (sample(a, b), sample(-a, -b)) {
                                    let mid = std::array::from_fn(|k| (p[k] + q[k]) * 0.5);
                                    if (luminance(p) - luminance(q)).abs() < 22.
                                        && (luminance(mid) - l * 255.).abs() > 65. - amount * 52.
                                    {
                                        candidates[n] = mid;
                                        n += 1;
                                    }
                                }
                            }
                            if n < 2 {
                                continue;
                            }
                            let target = std::array::from_fn(|k| {
                                candidates[..n].iter().map(|v| v[k]).sum::<f32>() / n as f32
                            });
                            mix(target, amount)
                        } else {
                            let [r, g, b] = rgb;
                            // Skin smoothing restricts the bilateral filter to warm skin tones.
                            let skin = if self.mode == Mode::Smooth {
                                ((r - b) / 22.).clamp(0., 1.)
                                    * ((r - g + 5.) / 12.).clamp(0., 1.)
                                    * ((g - b + 9.) / 14.).clamp(0., 1.)
                            } else {
                                1.
                            };
                            if skin == 0. {
                                continue;
                            }
                            let d = reach as i32;
                            let mut sum = rgb;
                            let mut total = 1.;
                            for dy in [-d, 0, d] {
                                for dx in [-d, 0, d] {
                                    if dx == 0 && dy == 0 {
                                        continue;
                                    }
                                    if let Some(v) = sample(dx, dy) {
                                        let delta =
                                            (0..3).map(|k| (rgb[k] - v[k]).powi(2)).sum::<f32>();
                                        let k = 1. / (1. + (delta / 1500.).powi(2));
                                        for c in 0..3 {
                                            sum[c] += v[c] * k;
                                        }
                                        total += k;
                                    }
                                }
                            }
                            mix(sum.map(|v| v / total), skin * amount)
                        }
                    }
                };
                let [r, g, b] = result.map(|v| v.round() as u8);
                *pixel = blend(old, Rgba([r, g, b, old[3]]), weight);
            }
        }
    }
}

fn track<T: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    v: &mut T,
    range: std::ops::RangeInclusive<T>,
    suffix: &str,
) {
    ui.horizontal(|ui| {
        let text = ui.label(tr(label));
        let width = (ui.available_width() - 65.).clamp(62., 340.);
        theme::adjustment_slider(ui, egui::Slider::new(v, range).suffix(suffix), width)
            .labelled_by(text.id);
    });
}

fn swatch(h: f32) -> Color32 {
    let [r, g, b] = hue_rgb(h).map(|c| (48. + c * 192.) as u8);
    Color32::from_rgb(r, g, b)
}

fn wheel(ui: &mut Ui, title: &str, v: &mut [i16; 2], diameter: f32) {
    let (rect, r) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::click_and_drag());
    let center = rect.center();
    let radius = diameter * 0.5 - 5.;
    if r.double_clicked() {
        *v = [0, 0]
    } else if let Some(p) = r.interact_pointer_pos() {
        let delta = p - center;
        let a = delta * (100. / delta.length().max(radius));
        *v = [a.x.round() as i16, a.y.round() as i16];
    }
    if r.has_focus() {
        let d = ui.input(|i| {
            [
                i.num_presses(egui::Key::ArrowRight) as i16
                    - i.num_presses(egui::Key::ArrowLeft) as i16,
                i.num_presses(egui::Key::ArrowDown) as i16
                    - i.num_presses(egui::Key::ArrowUp) as i16,
            ]
        });
        for k in 0..2 {
            v[k] = (v[k] + d[k]).clamp(-100, 100);
        }
    }
    if r.clicked() {
        r.request_focus();
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, true, tr(title)));
    r.on_hover_text(tr(title));
    let p = ui.painter();
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, Color32::from_gray(155));
    for i in 0..=48 {
        let angle = std::f32::consts::TAU * i as f32 / 48.;
        mesh.colored_vertex(
            center + egui::Vec2::angled(angle) * radius,
            swatch(angle.to_degrees()),
        );
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    p.add(mesh);
    let delta = vec2(v[0] as f32, v[1] as f32);
    let at = center + delta * (radius / delta.length().max(100.));
    p.circle_stroke(at, 4.5, Stroke::new(3., Color32::BLACK));
    p.circle_stroke(at, 4.5, Stroke::new(1.5, Color32::WHITE));
    let label = tr(title);
    let size = theme::caption_size(ui, label, 11.5, diameter);
    ui.add(egui::Label::new(egui::RichText::new(label).size(size)).truncate())
        .on_hover_text(label);
}

impl Settings {
    // Identify what differs when several steps use the same tool.
    pub(super) fn color_summary(&self) -> Option<String> {
        let names = match self.mode {
            Mode::Hsl => self
                .detail
                .hsl
                .iter()
                .zip(BANDS)
                .filter_map(|(values, (_, name))| (*values != [0; 3]).then_some(tr(name)))
                .collect::<Vec<_>>(),
            Mode::Grade => self
                .detail
                .wheels
                .iter()
                .zip(["Shadows", "Midtones", "Highlights"])
                .filter_map(|(values, name)| (*values != [0; 2]).then_some(tr(name)))
                .collect(),
            _ => return None,
        };
        (!names.is_empty()).then(|| names.join(" · "))
    }

    pub(super) fn creative_controls(&mut self, ui: &mut Ui, picking: &mut bool) {
        match self.mode {
            Mode::Hsl => {
                let key = ui.id().with("hsl-band");
                let mut index = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(0);
                ui.horizontal(|ui| {
                    let side = (ui.available_width() / 8.).min(39.);
                    ui.spacing_mut().item_spacing.x = 0.;
                    for (i, (h, label)) in BANDS.iter().enumerate() {
                        let (rect, r) = ui.allocate_exact_size(vec2(side, 32.), Sense::click());
                        if r.clicked() {
                            index = i;
                        }
                        r.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::RadioButton,
                                true,
                                index == i,
                                tr(label),
                            )
                        });
                        r.on_hover_text(tr(label));
                        let radius = (side * 0.30).min(10.);
                        ui.painter()
                            .circle_filled(rect.center(), radius, swatch(*h));
                        if self.detail.hsl[i] != [0; 3] {
                            ui.painter()
                                .circle_filled(rect.center(), 2.5, Color32::WHITE);
                            ui.painter().circle_stroke(
                                rect.center(),
                                2.5,
                                Stroke::new(1., Color32::BLACK),
                            );
                        }
                        if i == index {
                            ui.painter().circle_stroke(
                                rect.center(),
                                radius + 2.,
                                Stroke::new(1.5, ui.visuals().text_color()),
                            );
                        }
                    }
                });
                ui.data_mut(|d| d.insert_temp(key, index));
                ui.strong(tr(BANDS[index].1));
                let [h, s, l] = &mut self.detail.hsl[index];
                track(ui, "Hue", h, -180..=180, "°");
                track(ui, "Saturation", s, -100..=100, "%");
                track(ui, "Lightness", l, -100..=100, "%");
            }
            Mode::Grade => {
                ui.columns(3, |cols| {
                    for ((col, title), point) in cols
                        .iter_mut()
                        .zip(["Shadows", "Midtones", "Highlights"])
                        .zip(&mut self.detail.wheels)
                    {
                        let size = col.available_width().clamp(48., 100.);
                        col.vertical_centered(|ui| wheel(ui, title, point, size));
                    }
                });
            }
            Mode::Duotone => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr("Shadows"));
                    theme::color_picker(ui, &mut self.fill);
                    if ui
                        .add(ActionButton::new(Glyph::Swap, "Swap").compact(true))
                        .clicked()
                    {
                        std::mem::swap(&mut self.fill, &mut self.target);
                    }
                    ui.label(tr("Highlights"));
                    theme::color_picker(ui, &mut self.target);
                });
            }
            Mode::Balance => {
                ui.label(tr("Click a neutral grey or white part of the photo."));
                ui.horizontal(|ui| {
                    if ui
                        .add(ActionButton::new(Glyph::ReplaceColor, "Pick Color").toggle(*picking))
                        .clicked()
                    {
                        *picking = !*picking;
                    }
                    if let Some(color) = &mut self.from {
                        theme::color_picker(ui, color);
                    }
                });
                track(ui, "Strength", &mut self.strength, 0..=100, "%");
            }
            Mode::Invert => {}
            _ => {
                if self.mode == Mode::Motion {
                    track(ui, "Angle", &mut self.detail.angle, -180..=180, "°");
                }
                track(ui, "Strength", &mut self.strength, 1..=100, "%");
            }
        }
    }
}

pub(super) const QUICK: [Mode; 4] = [Mode::Color, Mode::Blur, Mode::Pixelate, Mode::Sharpen];

pub(super) const GROUPS: &[(&str, Glyph, &[Mode])] = &[
    (
        "Light & Color",
        Glyph::Color,
        &[Mode::Hsl, Mode::Balance, Mode::Grade, Mode::Light],
    ),
    (
        "Detail",
        Glyph::Detail,
        &[Mode::Dust, Mode::Smooth, Mode::Noise],
    ),
    (
        "Color Effects",
        Glyph::ColorPop,
        &[Mode::Replace, Mode::Mono, Mode::Duotone, Mode::Invert],
    ),
    (
        "Blur & Privacy",
        Glyph::Blur,
        &[Mode::Motion, Mode::Transparent],
    ),
    (
        "Retouch",
        Glyph::Heal,
        &[Mode::Heal, Mode::Stamp, Mode::DodgeBurn, Mode::RedEye],
    ),
    (
        "Creative",
        Glyph::Enhance,
        &[Mode::Pop, Mode::Spotlight, Mode::Fill],
    ),
];

pub(super) fn group(
    ui: &mut Ui,
    title: &'static str,
    icon: Glyph,
    adding: bool,
    available: &[Mode],
    show: impl FnOnce(&mut Ui),
) {
    let id = ui.make_persistent_id(("adjust-group", title, adding));
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let name = tr(title);
    let label = format!("{name} {}", if open { "▴" } else { "▾" });
    let result = ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
        let count = available.len().to_string();
        let mut r = ui.add(
            ActionButton::row(icon, &label)
                .key(&count)
                .quiet()
                .toggle(open),
        );
        if !open && !theme::touch(ui.ctx()) {
            r = r.on_hover_ui(|ui| {
                ui.set_max_width(240.);
                ui.strong(name);
                for &mode in available {
                    let (glyph, text) = mode.tool();
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                        super::super::panel_ui::glyph(
                            ui,
                            rect,
                            glyph,
                            ui.visuals().selection.stroke.color,
                        );
                        ui.label(tr(text));
                    });
                }
            });
        }
        if r.clicked() {
            open = !open;
            ui.data_mut(|d| d.insert_temp(id, open));
        }
        if open {
            ui.push_id(id, |ui| {
                let color = ui.visuals().selection.stroke.color;
                let base = ui.visuals().window_fill();
                egui::Frame::new()
                    .inner_margin(5)
                    .corner_radius(9)
                    .fill(base.lerp_to_gamma(color, 0.055))
                    .stroke(Stroke::new(1., base.lerp_to_gamma(color, 0.15)))
                    .show(ui, |ui| show(ui));
            });
        }
        r.clicked()
    });
    if open && result.inner {
        result
            .response
            .scroll_to_me_animation(Some(egui::Align::Min), egui::style::ScrollAnimation::none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn render(e: &RegionEffect, base: &RgbaImage) -> RgbaImage {
        let mut image = base.clone();
        e.apply(&mut image, 0, 0, base.width(), base.height());
        image
    }

    #[test]
    fn adjustment_groups_partition_the_tools_for_both_scopes() {
        for full in [true, false] {
            let listed = QUICK
                .iter()
                .chain(GROUPS.iter().flat_map(|group| group.2))
                .filter(|m| m.offered(full))
                .copied()
                .collect::<Vec<_>>();
            for (mode, _, name) in TOOLS {
                let count = listed.iter().filter(|m| **m == mode).count();
                assert_eq!(count, usize::from(mode.offered(full)), "{name} {full}");
            }
        }
    }

    #[test]
    fn hsl_tones_white_point_and_grading_keep_alpha_and_neutral_pixels() {
        let ctx = egui::Context::default();
        let source = RgbaImage::from_fn(4, 1, |x, _| {
            Rgba(
                [
                    [230, 25, 25, 180],
                    [10, 10, 255, 255],
                    [110, 110, 110, 125],
                    [135, 100, 82, 0],
                ][x as usize],
            )
        });
        let mut e = RegionEffect::new(&ctx, &source, 0., Mode::Hsl).unwrap();
        e.settings.detail.hsl[0] = [120, 0, 0];
        assert_eq!(e.inventory_note(0).as_deref(), Some(tr("Red")));
        let out = render(&e, &source);
        assert_eq!(out[(0, 0)].0, [25, 230, 25, 180]);
        for x in 1..4 {
            assert_eq!(out[(x, 0)], source[(x, 0)]);
        }
        e.settings.detail.hsl[5] = [0, -100, 0];
        let blue = render(&e, &source)[(1, 0)];
        assert_eq!(blue[0], blue[2]);
        e.quick_tool(&ctx, Mode::Balance);
        assert!(e.picking());
        e.pick(&ctx, [180, 130, 92]);
        let neutral = render(&e, &RgbaImage::from_pixel(1, 1, Rgba([180, 130, 92, 87])))[(0, 0)];
        assert_eq!(neutral[0], neutral[1]);
        assert_eq!(neutral[0], neutral[2]);
        assert_eq!(neutral[3], 87);
        e.quick_tool(&ctx, Mode::Grade);
        e.settings.detail.wheels[0] = [60, 0];
        let ramp = RgbaImage::from_fn(256, 1, |x, _| Rgba([x as u8; 4]));
        let graded = render(&e, &ramp);
        assert!(graded[(60, 0)][0] > graded[(60, 0)][2]);
        assert_eq!(graded[(255, 0)], ramp[(255, 0)]);
        assert_eq!(graded[(0, 0)], ramp[(0, 0)]);
        e.reset_tool(&ctx);
        assert_eq!(render(&e, &ramp), ramp);
    }

    #[test]
    fn cleanup_and_directional_blur_are_local_and_leave_transparency_intact() {
        let ctx = egui::Context::default();
        let mut base = RgbaImage::from_pixel(41, 41, Rgba([164, 109, 78, 255]));
        base[(20, 20)] = Rgba([255, 255, 255, 172]);
        base[(25, 25)] = Rgba([180, 124, 92, 255]);
        base[(16, 16)] = Rgba([232, 32, 31, 212]);
        base[(9, 9)] = Rgba([17, 23, 35, 0]);
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Dust).unwrap();
        e.settings.strength = 100;
        assert_eq!(render(&e, &base)[(20, 20)].0, [164, 109, 78, 172]);
        for mode in [Mode::Smooth, Mode::Noise] {
            e.quick_tool(&ctx, mode);
            let out = render(&e, &base);
            assert!(out[(25, 25)][0] < 180);
            assert_eq!(out[(9, 9)], base[(9, 9)]);
        }
        e.quick_tool(&ctx, Mode::RedEye);
        let eyes = render(&e, &base);
        assert!(eyes[(16, 16)][0] < 175);
        assert_eq!(eyes[(10, 10)], base[(10, 10)]);
        e.quick_tool(&ctx, Mode::Motion);
        let horizontal = render(&e, &base);
        e.settings.detail.angle = 90;
        let vertical = render(&e, &base);
        assert_eq!(horizontal[(20, 21)], base[(20, 21)]);
        assert_ne!(vertical[(20, 21)], base[(20, 21)]);
        assert_eq!(horizontal[(20, 20)][3], 172);
        e.quick_tool(&ctx, Mode::Duotone);
        let bw = RgbaImage::from_fn(2, 1, |x, _| {
            Rgba([255 * x as u8, 255 * x as u8, 255 * x as u8, 255])
        });
        let out = render(&e, &bw);
        assert_eq!(&out[(0, 0)].0[..3], &e.settings.fill);
        assert_eq!(&out[(1, 0)].0[..3], &e.settings.target);
    }

    #[test]
    fn range_masks_use_each_step_input_and_combine_with_the_rotated_selection() {
        let ctx = egui::Context::default();
        let src = RgbaImage::from_fn(64, 64, |x, y| {
            let v = if x < 32 { 50 } else { 210 };
            Rgba([v, v, if y < 32 { v } else { 0 }, 175])
        });
        let mut e = RegionEffect::new(&ctx, &src, 0., Mode::Invert).unwrap();
        e.shape = Shape::Ellipse;
        e.rotation = 17.;
        e.settings.range.high = 35;
        e.sampling_range = true;
        e.pick(&ctx, [50; 3]);
        e.settings.range.tolerance = 2;
        let first = render(&e, &src);
        assert_eq!(first[(20, 20)].0, [205, 205, 205, 175]);
        assert_eq!(first[(1, 1)], src[(1, 1)]);
        assert_eq!(first[(20, 42)], src[(20, 42)]);
        assert_eq!(first[(40, 20)], src[(40, 20)]);
        e.add_step(&ctx, Mode::Invert);
        e.settings.range.low = 70;
        assert_eq!(render(&e, &src)[(20, 20)], src[(20, 20)]);
        let saved = e.save_effect().0;
        let reopened = e.restore_effect(&ctx, saved, None).unwrap();
        assert_eq!(render(&e, &src), render(&reopened, &src));
        e.settings.range.low = 101;
        assert!(e.restore_effect(&ctx, e.save_effect().0, None).is_err());
    }

    #[test]
    fn shadow_range_for_guides_measures_the_same_pixels_after_brightening() {
        let ctx = egui::Context::default();
        let input = RgbaImage::from_fn(20, 20, |x, _| {
            if x < 10 {
                Rgba([20, 20, 20, 128])
            } else {
                Rgba([240; 4])
            }
        });
        let mut e = RegionEffect::new(&ctx, &input, 0., Mode::Color).unwrap();
        e.settings.range.high = 35;
        let selected = e.color_sample(&input, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)));
        let bright = RgbaImage::from_pixel(20, 20, Rgba([255; 4]));
        let after = RegionEffect::guide_output(&bright, &selected);
        assert_eq!(after[(0, 0)].0, [255, 255, 255, 128]);
        assert_eq!(after[(19, 0)][3], 0);
    }

    #[test]
    fn dodge_and_burn_remember_each_stroke_and_follow_the_area() {
        let ctx = egui::Context::default();
        let base = RgbaImage::from_pixel(100, 100, Rgba([120, 120, 120, 144]));
        for full in [true, false] {
            let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Select).unwrap();
            e.choose_tool(&ctx, Mode::DodgeBurn, full);
            let rect = Rect::from_min_max(pos2(0.1, 0.1), pos2(0.7, 0.7));
            e.stroke_at(pos2(0.3, 0.3), true, rect);
            e.settings.detail.burn = true;
            e.stroke_at(pos2(0.5, 0.3), true, rect);
            let restored = e.restore_effect(&ctx, e.save_effect().0, None).unwrap();
            let mut out = base.clone();
            restored.apply(&mut out, 20, 20, 60, 60);
            let delta = if full { 0 } else { 10 };
            assert!(out[(30 + delta, 30 + delta)][0] > 120);
            assert!(out[(50 + delta, 30 + delta)][0] < 120);
            assert_eq!(out[(50 + delta, 30 + delta)][3], 144);
            assert_eq!(out[(10, 10)], base[(10, 10)]);
            e.brush.undo();
            assert_eq!(render(&e, &base)[(50, 30)], base[(50, 30)]);
        }
    }

    #[test]
    fn repeated_color_steps_use_independent_recipes_and_analyze_the_correct_prefix() {
        let ctx = egui::Context::default();
        let base = RgbaImage::from_pixel(20, 20, Rgba([50, 90, 120, 255]));
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Color).unwrap();
        let first = Adjustments::presets()[2].1;
        let second = Adjustments::presets()[4].1;
        e.set_color(&ctx, first);
        let before = render(&e, &base);
        e.add_step(&ctx, Mode::Color);
        e.set_color(&ctx, second);
        assert_eq!(e.current_step(), 1);
        let mut input = base.clone();
        e.color_input(&mut input, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)));
        assert_eq!(input, before);
        let combined = render(&e, &base);
        e.select_step(&ctx, 0);
        assert_eq!(e.color(), first);
        assert_eq!(combined, render(&e, &base));
        e.select_step(&ctx, 1);
        assert_eq!(e.color(), second);
        e.flip_step(1);
        assert_eq!(render(&e, &base), before);
        e.flip_step(1);
        assert!(e.delete_inventory_step(&ctx, 0));
        assert_eq!(e.color(), second);
    }
}
