use super::*;
use image::{Pixel, Rgba, RgbaImage};

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct FrameStyle {
    border: u8,
    rgb: [u8; 3],
    shadow: u8,
    #[serde(default = "default_softness")]
    softness: u8,
}
// 50 reproduces the original falloff for projects saved before 4.6.
fn default_softness() -> u8 {
    50
}
impl Default for FrameStyle {
    fn default() -> Self {
        Self {
            border: 0,
            rgb: [255; 3],
            shadow: 0,
            softness: default_softness(),
        }
    }
}
impl FrameStyle {
    pub(super) fn valid(self) -> bool {
        self.border <= 12 && self.shadow <= 100 && self.softness <= 100
    }
    fn layers(self, r: Rect) -> impl Iterator<Item = (Rect, u8)> {
        let offset = r.size().min_elem() * 0.055;
        let blur = offset * f32::from(self.softness) / 50.;
        (0..8).filter(move |_| self.shadow > 0).map(move |n| {
            let rect = r
                .translate(vec2(0., offset * 0.55))
                .expand(blur * n as f32 / 8.);
            (rect, ((self.shadow as f32 * 0.26).round() as u8).max(1))
        })
    }
    pub(super) fn paint_shadow(
        self,
        p: &egui::Painter,
        r: Rect,
        c: egui::CornerRadius,
        tilt: Option<usize>,
    ) {
        for (rect, a) in self.layers(r) {
            if let Some(i) = tilt {
                p.add(egui::Shape::convex_polygon(
                    shapes::outline(rect, i, false),
                    Color32::from_black_alpha(a),
                    egui::Stroke::NONE,
                ));
            } else {
                p.rect_filled(rect, c, Color32::from_black_alpha(a));
            }
        }
    }
    pub(super) fn paint_border(
        self,
        p: &egui::Painter,
        r: Rect,
        c: egui::CornerRadius,
        tilt: Option<usize>,
    ) {
        if self.border == 0 {
            return;
        }
        let [red, g, b] = self.rgb;
        let w = r.size().min_elem() * f32::from(self.border) / 100.;
        let stroke = egui::Stroke::new(w, Color32::from_rgb(red, g, b));
        if let Some(i) = tilt {
            p.add(egui::Shape::closed_line(
                shapes::outline(r.shrink(w * 0.5), i, false),
                stroke,
            ));
        } else {
            p.rect_stroke(r, c, stroke, StrokeKind::Inside);
        }
    }
    pub(super) fn draw(
        self,
        out: &mut RgbaImage,
        pixels: &mut RgbaImage,
        r: Rect,
        radii: [f32; 2],
        tilt: Option<usize>,
    ) {
        let v = r.size();
        let distance = |p: Vec2, size: Vec2| {
            let radius = radii[usize::from(p.y > 0.)];
            let q = p.abs() - size * 0.5 + Vec2::splat(radius);
            q.max(Vec2::ZERO).length() + q.max_elem().min(0.) - radius
        };
        if self.border > 0 {
            let w = v.min_elem() * f32::from(self.border) / 100.;
            for (x, y, p) in pixels.enumerate_pixels_mut() {
                let point = vec2(x as f32 + 0.5, y as f32 + 0.5) - v * 0.5;
                if distance(point, v) >= -w {
                    let [r, g, b] = self.rgb;
                    *p = Rgba([r, g, b, 255]);
                }
            }
        }
        let rot = egui::emath::Rot2::from_angle(-tilt.map_or(0., shapes::tilt));
        for (rect, a) in self.layers(r) {
            let bounds = tilt.map_or(rect, |i| {
                Rect::from_points(&shapes::outline(rect, i, false))
            });
            for y in bounds.top() as u32..(bounds.bottom().ceil() as u32).min(out.height()) {
                for x in bounds.left() as u32..(bounds.right().ceil() as u32).min(out.width()) {
                    let point = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                    if distance(rot * (point - rect.center()), rect.size()) <= 0. {
                        out[(x, y)].blend(&Rgba([0, 0, 0, a]));
                    }
                }
            }
        }
    }
}
impl Editor {
    pub(super) fn frame_controls(&mut self, ui: &mut Ui) {
        let old = self.plan.photos[self.selected].style;
        let mut style = old;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Border"));
            theme::color_picker(ui, &mut style.rgb);
        });
        let width = (ui.available_width() - 58.).max(64.);
        let slider = theme::adjustment_slider(
            ui,
            egui::Slider::new(&mut style.border, 0..=12).suffix("%"),
            width,
        );
        if slider.has_focus() {
            self.focused_slider = Some(slider.id);
        }
        if crate::theme::repeat_click(ui, &slider) {
            style.border = 0;
        }
        ui.label(tr("Shadow"));
        let slider = theme::adjustment_slider(
            ui,
            egui::Slider::new(&mut style.shadow, 0..=100).suffix("%"),
            width,
        );
        if slider.has_focus() {
            self.focused_slider = Some(slider.id);
        }
        if crate::theme::repeat_click(ui, &slider) {
            style.shadow = 0;
        }
        if style.shadow > 0 {
            ui.label(tr("Softness"));
            let softness = theme::adjustment_slider(
                ui,
                egui::Slider::new(&mut style.softness, 0..=100).suffix("%"),
                width,
            );
            if softness.has_focus() {
                self.focused_slider = Some(softness.id);
            }
            if theme::repeat_click(ui, &softness) {
                style.softness = default_softness();
            }
        }
        let all = self.plan.photos.iter().any(|p| p.style != style)
            && ui
                .add(ActionButton::row(Glyph::List, tr("Apply to all")))
                .clicked();
        if style != old || all {
            for i in 0..self.plan.photos.len() {
                if all || self.marked(i) {
                    self.plan.photos[i].style = style;
                }
            }
        }
    }
    pub(in crate::viewer) fn duplicate_design(&mut self, paths: Vec<PathBuf>) {
        self.change_sources(paths, true);
    }
    pub(in crate::viewer) fn replace_all(&mut self, paths: Vec<PathBuf>) {
        self.change_sources(paths, false)
    }
    fn change_sources(&mut self, paths: Vec<PathBuf>, duplicate: bool) {
        let n = self.plan.photos.len();
        if n == 0
            || paths.len() != n
            || paths.iter().collect::<std::collections::HashSet<_>>().len() != n
            || paths.iter().any(|p| !decode::recognized_path(p))
        {
            self.message = Some(Err(format!("{} · {n}", tr("Choose photos"))));
            return;
        }
        self.history.push(self.plan.clone());
        for (photo, path) in self.plan.photos.iter_mut().zip(paths) {
            photo.path = path;
            if !duplicate {
                continue;
            }
            photo.zoom = 1.;
            photo.focus = Vec2::splat(0.5);
        }
        if duplicate {
            self.document = None;
        }
        self.select_one(0);
        self.message = None;
        self.sync();
    }
}

impl Plan {
    pub(super) fn valid_canvas([w, h]: [u32; 2]) -> bool {
        (320..=6000).contains(&w) && (320..=6000).contains(&h) && w.max(h) <= w.min(h) * 3
    }
    // Matching sorted aspect ratios minimizes the sum of absolute log-ratio
    // distances. Keep ties stable and never assign a photo to a vacant slot.
    fn arrange(&mut self, aspects: &[f32]) {
        let slots = self.scene(self.template).slots;
        if aspects.len() != self.photos.len()
            || (0..self.photos.len()).any(|i| self.frame_of(i) >= slots.len())
        {
            return;
        }
        let mut targets = (0..self.photos.len()).collect::<Vec<_>>();
        let mut sources = targets.clone();
        targets.sort_by(|&i, &j| {
            slots[self.frame_of(i)]
                .aspect_ratio()
                .total_cmp(&slots[self.frame_of(j)].aspect_ratio())
        });
        sources.sort_by(|&i, &j| aspects[i].total_cmp(&aspects[j]));
        let original = self.photos.clone();
        for (to, from) in targets.into_iter().zip(sources) {
            self.photos[to] = original[from].clone();
        }
    }
}
impl Editor {
    fn match_framing(&mut self) {
        let source = &self.plan.photos[self.selected];
        let (focus, zoom) = (source.focus, source.zoom);
        for i in 0..self.plan.photos.len() {
            if self.marked(i) {
                self.plan.photos[i].focus = focus;
                self.plan.photos[i].zoom = zoom;
            }
        }
    }
    pub(super) fn arrangement_controls(&mut self, ui: &mut Ui, action: &mut Action) {
        if self.plan.photos.len() < 2 {
            return;
        }
        let multiple = (0..self.plan.photos.len()).any(|i| i != self.selected && self.marked(i));
        if multiple
            && ui
                .add(ActionButton::row(Glyph::Crop, tr("Match framing")))
                .clicked()
        {
            self.match_framing();
        }
        ui.collapsing(tr("Arrange photos"), |ui| {
            let aspects = (0..self.plan.photos.len())
                .map(|i| self.texture(i).map(|t| t.aspect_ratio()))
                .collect::<Option<Vec<_>>>();
            if ui
                .add_enabled(
                    aspects.is_some() && self.plan.frames_match(),
                    ActionButton::row(Glyph::Swap, tr("Smart arrangement")),
                )
                .clicked()
            {
                let path = self.plan.photos[self.selected].path.clone();
                self.plan.arrange(&aspects.unwrap());
                let pos = self
                    .plan
                    .photos
                    .iter()
                    .position(|p| p.path == path)
                    .unwrap();
                self.select_one(pos);
            }
            if !self.plan.wall
                && ui
                    .add(ActionButton::row(Glyph::Refresh, tr("Shuffle layout")))
                    .clicked()
            {
                let next = fastrand::choice(
                    Template::ALL
                        .into_iter()
                        .filter(|&t| t != self.plan.template && t != Template::Custom)
                        .collect::<Vec<_>>(),
                )
                .unwrap();
                self.plan.choose_template(next);
                self.designer.editing = false;
                self.reframing = false;
            }
            if ui
                .add(ActionButton::row(Glyph::Swap, tr("Replace all photos…")))
                .on_hover_text(format!(
                    "{} · {}",
                    tr("Choose photos"),
                    self.plan.photos.len()
                ))
                .clicked()
            {
                *action = Action::ReplaceAll;
            }
        });
    }
    pub(super) fn custom_size(&mut self, ui: &mut Ui) {
        let size = self.plan.size();
        let response = ui.collapsing(tr("Custom size"), |ui| {
            let fields = self
                .extras
                .dimensions
                .get_or_insert_with(|| [size.x.to_string(), size.y.to_string()]);
            ui.horizontal_wrapped(|ui| {
                for (n, field) in fields.iter_mut().enumerate() {
                    if n != 0 {
                        ui.label("×");
                    }
                    ui.add(
                        egui::TextEdit::singleline(field)
                            .desired_width(53.)
                            .char_limit(4),
                    )
                    .on_hover_text(tr(if n == 0 { "Width" } else { "Height" }));
                }
                ui.label("px");
                let dims = fields
                    .each_ref()
                    .map(|f| f.parse::<u32>().unwrap_or_default());
                if ui
                    .add_enabled(
                        Plan::valid_canvas(dims),
                        ActionButton::new(Glyph::Check, "Apply").compact(true),
                    )
                    .clicked()
                {
                    self.plan.canvas = Some(dims);
                }
                if !Plan::valid_canvas(dims) {
                    ui.weak("320–6000 px · 1:3 – 3:1");
                }
            });
        });
        if response.body_response.is_none() {
            self.extras.dimensions = None;
        }
    }
}

#[test]
fn arrange_matches_distinct_shapes_and_preserves_custom_size_and_framing() {
    let ctx = egui::Context::default();
    let tmp = tempfile::tempdir().unwrap();
    let paths = (0..4)
        .map(|i| tmp.path().join(format!("{i}.png")))
        .collect::<Vec<_>>();
    for path in &paths {
        RgbaImage::new(30, 40).save(path).unwrap();
    }
    let mut e = Editor::new(&ctx, paths.clone());
    e.plan.canvas = Some([1900, 1240]);
    assert!(Plan::valid_canvas([1900, 1240]));
    for dims in [[0, 1], [320, 6000], [6600, 6600]] {
        assert!(!Plan::valid_canvas(dims));
    }
    e.plan.template = Template::Spotlight;
    let slots = e.plan.scene(e.plan.template).slots;
    let aspects: Vec<_> = slots
        .iter()
        .rev()
        .take(paths.len())
        .map(|r| r.aspect_ratio())
        .collect();
    e.plan.arrange(&aspects);
    for (i, p) in e.plan.photos.iter().enumerate() {
        let idx = paths.iter().position(|path| path == &p.path).unwrap();
        assert_eq!(slots[e.plan.frame_of(i)].aspect_ratio(), aspects[idx]);
    }
    e.select_one(0);
    e.plan.photos[0].zoom = 2.;
    e.plan.photos[0].focus = vec2(0.4, 0.6);
    let _ = ctx.run(
        egui::RawInput {
            modifiers: egui::Modifiers::SHIFT,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| e.photo_click(1, &ui.label("B")));
        },
    );
    e.match_framing();
    assert_eq!(e.plan.photos[1].zoom, 2.);
    assert_eq!(e.plan.photos[1].focus, vec2(0.4, 0.6));
    assert_eq!(e.plan.photos[2].zoom, 1.);
    let before = e.plan.clone();
    e.replace_all(paths[0..2].to_vec());
    assert!(e.plan == before);
    let mut new = paths.clone();
    new.rotate_right(1);
    e.replace_all(new.clone());
    assert_eq!(e.plan.photos[0].path, new[0]);
    assert_eq!(e.plan.photos[1].zoom, 2.);
    let file = tmp.path().join("custom.seyir");
    project::save(file.clone(), e.plan.clone(), false, None).unwrap();
    let reopened = project::open(file).unwrap();
    let saved = reopened.plan;
    assert!(saved.template == Template::Spotlight);
    assert_eq!(saved.size(), vec2(1900., 1240.));
    assert!(project::valid(&saved));
    assert_eq!(saved.render().unwrap().dimensions(), (1900, 1240));
}
