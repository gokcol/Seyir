//! Adjustments share one placement and coverage mask. The selected adjustment
//! stays in RegionEffect::settings so the original single-tool editor can edit it.
use super::*;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Stack {
    pub(super) others: Vec<Settings>,
    pub(super) index: usize,
}

impl Mode {
    pub(super) fn stackable(self) -> bool {
        !self.insert() && !matches!(self, Self::Select | Self::Heal)
    }
}

impl Stack {
    pub(super) fn valid(&self, current: Settings) -> bool {
        if self.index > self.others.len() || self.others.len() >= TOOLS.len() {
            return false;
        }
        let mut seen = vec![];
        std::iter::once(&current).chain(&self.others).all(|s| {
            if (!self.others.is_empty() || s.disabled) && !s.mode.stackable()
                || seen.contains(&s.mode)
            {
                return false;
            }
            seen.push(s.mode);
            (0..=100).contains(&s.opacity)
                && (0..=100).contains(&s.strength)
                && (0..=100).contains(&s.tolerance)
                && s.local
                    .iter()
                    .chain([&s.shadows, &s.highlights])
                    .all(|n| (-100..=100).contains(n))
        })
    }
}

impl RegionEffect {
    pub(super) fn steps(&self) -> impl Iterator<Item = Settings> + '_ {
        let (before, after) = self.stack.others.split_at(self.stack.index);
        before
            .iter()
            .chain(std::iter::once(&self.settings))
            .chain(after)
            .copied()
    }

    pub(super) fn enabled_step(&self, s: Settings) -> bool {
        if s.disabled || (s.opacity == 0 && !s.mode.insert()) {
            return false;
        }
        match s.mode {
            Mode::Select => false,
            Mode::Heal => self.brush.active(),
            Mode::Stamp => self.stamp.active(),
            Mode::Color => s.local != [0; 5],
            Mode::Light => s.shadows != 0 || s.highlights != 0,
            Mode::Paste | Mode::Emoji | Mode::Text | Mode::Svg | Mode::Watermark => {
                self.overlay().is_some_and(|p| p.opacity > 0)
            }
            Mode::Replace => s.from.is_some_and(|v| v != s.target),
            _ => true,
        }
    }

    pub(crate) fn composite(&self) -> bool {
        !self.stack.others.is_empty()
            || matches!(
                self.mode(),
                Mode::Transparent | Mode::Stamp | Mode::Spotlight | Mode::Pop
            )
    }

    pub(crate) fn add_step(&mut self, ctx: &egui::Context, mode: Mode) {
        if !self.mode().stackable() || !mode.stackable() || self.steps().any(|s| s.mode == mode) {
            return;
        }
        self.stack.others.insert(self.stack.index, self.settings);
        self.stack.index = self.stack.others.len();
        self.change(
            ctx,
            Settings {
                mode,
                ..Default::default()
            },
        );
    }

    fn update_steps(&mut self, ctx: &egui::Context, mut list: Vec<Settings>, index: usize) {
        if !list.iter().any(|s| s.mode == Mode::Stamp) {
            self.stamp = Default::default();
        }
        let former_stack = !self.stack.others.is_empty();
        self.stack.index = index;
        let current = if list.is_empty() {
            Settings {
                mode: Mode::Select,
                ..Default::default()
            }
        } else {
            list.remove(index)
        };
        self.stack.others = list;
        // Returning to a single adjustment must rebuild the single-tool texture
        // even when the selected settings did not change.
        if former_stack && self.stack.others.is_empty() && current == self.settings {
            self.rebuild(ctx, current);
            return;
        }
        self.change(ctx, current);
    }

    pub(super) fn select_step(&mut self, ctx: &egui::Context, index: usize) {
        let list = self.steps().collect();
        self.update_steps(ctx, list, index);
    }

    pub(crate) fn stacked(&self) -> bool {
        !self.stack.others.is_empty()
    }

    // Inserts and healing have their own placement and editing controls.
    // Keep the existing stack in place and start the new tool on a copy of
    // its selection. Only split once the insert/tool choice is confirmed.
    pub(crate) fn separate_stack(&mut self) -> Option<Self> {
        if !self.stacked() {
            return None;
        }
        let mut next = self.fresh();
        next.shape = self.shape.clone();
        next.rotation = self.rotation;
        next.feather = self.feather;
        next.mask = self.mask.clone();
        Some(std::mem::replace(self, next))
    }

    pub(crate) fn can_make_transparent(&self) -> bool {
        !self.mode().insert()
            && !self.healing()
            && !self
                .steps()
                .any(|s| s.mode == Mode::Transparent && self.enabled_step(s))
    }

    pub(crate) fn make_transparent(&mut self, ctx: &egui::Context) {
        if !self.can_make_transparent() {
            return;
        }
        let existing = self.steps().position(|s| s.mode == Mode::Transparent);
        if self.mode() == Mode::Select {
            self.quick_tool(ctx, Mode::Transparent);
        } else if let Some(index) = existing {
            // Reuse the inactive step last, so a later fill can't cover the result.
            let mut steps: Vec<_> = self.steps().collect();
            let mut clear = steps.remove(index);
            clear.disabled = false;
            clear.opacity = 100;
            steps.push(clear);
            let last = steps.len() - 1;
            self.update_steps(ctx, steps, last);
        } else {
            self.add_step(ctx, Mode::Transparent);
        }
    }

    pub(crate) fn can_add_step(&self) -> bool {
        self.mode().stackable()
            && self.stack.others.len() + 1 < TOOLS.iter().filter(|(m, _, _)| m.stackable()).count()
    }

    pub(super) fn adjustment_controls(&mut self, ui: &mut egui::Ui) {
        if self.stack.others.is_empty() && !self.settings.disabled {
            return;
        }
        let mut list: Vec<_> = self.steps().collect();
        let mut index = self.stack.index;
        let mut remove = None;
        let mut movement = None;
        let mut changed = false;
        ui.separator();
        let count = list.len();
        for (i, s) in list.iter_mut().enumerate() {
            ui.push_id(("adjustment", i), |ui| {
                ui.horizontal(|ui| {
                    let (icon, label) = s.mode.tool();
                    // Differentiate row actions from the area strip and other steps.
                    let command = |key: &str| format!("{} · {}", tr(key), tr(label));
                    let show = if s.disabled {
                        "Enable adjustment"
                    } else {
                        "Disable adjustment"
                    };
                    if ui
                        .add(
                            ActionButton::new(Glyph::Eye, &command(show))
                                .compact(true)
                                .toggle(!s.disabled),
                        )
                        .clicked()
                    {
                        s.disabled = !s.disabled;
                        changed = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(ActionButton::new(Glyph::Trash, &command("Remove")).compact(true))
                            .clicked()
                        {
                            remove = Some(i);
                        }
                        if count > 1 {
                            for (allowed, glyph, key, dest) in [
                                (i + 1 < count, Glyph::Down, "Move down", i + 1),
                                (i > 0, Glyph::Up, "Move up", i.saturating_sub(1)),
                            ] {
                                if ui
                                    .add_enabled(
                                        allowed,
                                        ActionButton::new(glyph, &command(key)).compact(true),
                                    )
                                    .clicked()
                                {
                                    movement = Some((i, dest));
                                }
                            }
                        }
                        if ui
                            .add(ActionButton::row(icon, tr(label)).toggle(i == index))
                            .clicked()
                        {
                            index = i;
                            changed = true;
                        }
                    });
                })
            });
        }
        if let Some(i) = remove {
            list.remove(i);
            index = index
                .saturating_sub(usize::from(i < index))
                .min(list.len().saturating_sub(1));
            changed = true;
        }
        if let Some((i, j)) = movement {
            list.swap(i, j);
            index = j;
            changed = true;
        }
        if changed {
            self.update_steps(ui.ctx(), list, index);
        }
    }
}

impl Settings {
    pub(super) fn apply_mask(self, image: &mut RgbaImage, frame: &Placement, mask: &Coverage) {
        let [x, y, w, h] = frame.bounds;
        if self.mode == Mode::Transparent {
            for j in 0..h {
                for i in 0..w {
                    let pixel = &mut image[(x + i, y + j)];
                    let keep = 255 - u32::from(self.weight(mask.at(i, j)));
                    if keep == 255 {
                        continue;
                    }
                    pixel[3] = ((u32::from(pixel[3]) * keep + 127) / 255) as u8;
                    if pixel[3] == 0 {
                        *pixel = Rgba([0; 4]);
                    }
                }
            }
            return;
        }
        // Outside effects include holes and the entire image beyond the frame.
        for (i, j, pixel) in image.enumerate_pixels_mut() {
            if pixel[3] == 0 {
                continue;
            }
            let inside = if (x..x + w).contains(&i) && (y..y + h).contains(&j) {
                mask.at(i - x, j - y)
            } else {
                0
            };
            let rgb = [pixel[0], pixel[1], pixel[2]].map(f32::from);
            let adjusted = if self.mode == Mode::Pop {
                if inside == 255 {
                    continue;
                }
                let grey = luminance(rgb);
                rgb.map(|v| v + (grey - v) * (1. - inside as f32 / 255.))
            } else {
                let strength = self.strength as f32 / 100.;
                let shift = (inside as f32 / 255. * 1.05 - 0.72) * strength;
                rgb.map(|v| {
                    if shift < 0. {
                        v * (1. + shift)
                    } else {
                        v + (255. - v) * shift
                    }
                })
            };
            for (c, val) in adjusted.into_iter().enumerate() {
                pixel[c] = (rgb[c] + (val - rgb[c]) * self.opacity as f32 / 100.).round() as u8;
            }
        }
    }
}

impl RegionEffect {
    // Return straight RGBA with the exact same rotated, antialiased mask as
    // Apply. Clear hidden RGB bytes before handing off to another app.
    pub(crate) fn extract(&self, image: &RgbaImage, rect: [u32; 4]) -> (RgbaImage, [u32; 4]) {
        let frame = Placement::new(rect, self.rotation, [image.width(), image.height()]);
        let [x, y, w, h] = frame.bounds;
        let mask = self.coverage(&frame);
        let pixels = RgbaImage::from_fn(w, h, |i, j| {
            let mut p = image[(x + i, y + j)];
            p[3] = ((u32::from(p[3]) * u32::from(mask.at(i, j)) + 127) / 255) as u8;
            if p[3] == 0 { Rgba([0; 4]) } else { p }
        });
        (pixels, frame.bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn photo() -> RgbaImage {
        RgbaImage::from_fn(100, 100, |x, y| Rgba([x as u8 + 100, y as u8, 70, 255]))
    }

    #[test]
    fn selection_menu_reuses_inactive_transparency_and_protects_inserted_images() {
        let ctx = egui::Context::default();
        let base = photo();
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Select).unwrap();
        e.make_transparent(&ctx);
        assert!(!e.can_make_transparent());
        e.settings.disabled = true;
        e.add_step(&ctx, Mode::Fill);
        assert!(e.can_make_transparent());
        e.make_transparent(&ctx);
        assert_eq!(e.steps().count(), 2);
        assert!(!e.can_make_transparent());
        let mut result = base.clone();
        e.apply(&mut result, 10, 10, 80, 80);
        assert_eq!(result[(50, 50)][3], 0);
        assert!(e.paste(&ctx, Ok(base)));
        assert!(!e.can_make_transparent());
        e.make_transparent(&ctx);
        assert!(e.has_insert() && e.mode() == Mode::Paste);
    }

    #[test]
    fn same_selection_order_visibility_replacement_and_saved_settings() {
        let ctx = egui::Context::default();
        let base = photo();
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Fill).unwrap();
        e.settings.fill = [200, 50, 20];
        e.shape = Shape::Ellipse;
        e.add_step(&ctx, Mode::Mono);
        e.add_step(&ctx, Mode::Mono);
        e.add_step(&ctx, Mode::Heal);
        assert_eq!(e.steps().count(), 2);
        let paint = |effect: &RegionEffect| {
            let mut out = base.clone();
            effect.apply(&mut out, 10, 10, 80, 80);
            assert_eq!(out[(10, 10)], base[(10, 10)]);
            out
        };
        let grey = paint(&e);
        assert_eq!(grey[(50, 50)][0], grey[(50, 50)][1]);
        let before = e.clone();
        e.quick_tool(&ctx, Mode::Fill);
        assert!(e.same_edit(&before));
        let mut steps: Vec<_> = e.steps().collect();
        steps.swap(0, 1);
        e.update_steps(&ctx, steps.clone(), 1);
        assert_eq!(paint(&e)[(50, 50)], Rgba([200, 50, 20, 255]));
        steps[1].disabled = true;
        e.update_steps(&ctx, steps.clone(), 0);
        let disabled = paint(&e);
        assert_ne!(disabled, grey);
        assert_eq!(disabled[(50, 50)][0], disabled[(50, 50)][1]);
        let (record, _) = e.save_effect();
        let json = serde_json::to_vec(&record).unwrap();
        let restored = e
            .restore_effect(&ctx, serde_json::from_slice(&json).unwrap(), None)
            .unwrap();
        assert!(restored.same_edit(&e));
        assert_eq!(paint(&restored), disabled);
        e.update_steps(&ctx, vec![steps[0]], 0);
        assert!(!e.composite());
        assert_eq!(paint(&e), disabled);
        assert_eq!(e.filtered.dimensions(), base.dimensions());
        e.update_steps(&ctx, vec![], 0);
        assert!(!e.active());
    }

    #[test]
    fn blur_and_pixelate_read_the_previous_step_after_an_order_change() {
        let ctx = egui::Context::default();
        let base = photo();
        for mode in [Mode::Blur, Mode::Pixelate] {
            let mut e = RegionEffect::new(&ctx, &base, 0., mode).unwrap();
            e.add_step(&ctx, Mode::Fill);
            e.settings.fill = [220, 35, 16];
            let mut steps: Vec<_> = e.steps().collect();
            steps.swap(0, 1);
            e.update_steps(&ctx, steps, 1);
            let mut out = base.clone();
            e.apply(&mut out, 10, 10, 80, 80);
            assert_eq!(out[(50, 50)], Rgba([220, 35, 16, 255]));
            assert_eq!(out[(3, 5)], base[(3, 5)]);
            e.add_step(&ctx, Mode::Color);
            e.settings.local[1] = 45;
            e.add_step(&ctx, Mode::Sharpen);
            let mut brighter = base.clone();
            e.apply(&mut brighter, 10, 10, 80, 80);
            assert!(brighter[(50, 50)][1] > out[(50, 50)][1]);
            assert_eq!(brighter[(3, 5)], base[(3, 5)]);
        }
    }

    #[test]
    fn old_documents_load_and_invalid_stacks_are_rejected() {
        let ctx = egui::Context::default();
        let e = RegionEffect::new(&ctx, &photo(), 0., Mode::Blur).unwrap();
        let mut old = serde_json::to_value(e.save_effect().0).unwrap();
        for key in ["stack", "stamp"] {
            old.as_object_mut().unwrap().remove(key);
        }
        old["settings"].as_object_mut().unwrap().remove("disabled");
        assert!(
            e.restore_effect(&ctx, serde_json::from_value(old).unwrap(), None)
                .unwrap()
                .same_edit(&e)
        );
        for stack in [
            Stack {
                index: 1,
                others: vec![],
            },
            Stack {
                index: 0,
                others: vec![e.settings],
            },
            Stack {
                index: 0,
                others: vec![Settings {
                    mode: Mode::Paste,
                    ..Default::default()
                }],
            },
            Stack {
                index: 0,
                others: vec![Settings {
                    mode: Mode::Light,
                    shadows: 101,
                    ..Default::default()
                }],
            },
        ] {
            let mut record = e.save_effect().0;
            record.stack = stack;
            assert!(e.restore_effect(&ctx, record, None).is_err());
        }
    }

    #[test]
    fn rotated_cutout_and_transparency_are_complementary_with_feather_and_a_hole() {
        let ctx = egui::Context::default();
        let base = RgbaImage::from_pixel(100, 100, Rgba([145, 31, 8, 177]));
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Transparent).unwrap();
        let ring = |a: f32, b: f32| vec![pos2(a, a), pos2(b, a), pos2(b, b), pos2(a, b)];
        e.shape = Shape::Combined(vec![ring(0., 1.), ring(0.3, 0.7)].into());
        e.rotation = 31.;
        e.feather = 18;
        let (cut, [x, y, w, h]) = e.extract(&base, [10, 20, 80, 60]);
        let mut out = base.clone();
        e.apply(&mut out, 10, 20, 80, 60);
        assert!(w > 80 && h > 60);
        assert_eq!(out[(50, 50)], base[(50, 50)]);
        assert!(cut.pixels().any(|p| p[3] > 0 && p[3] < 177));
        assert!(out.pixels().any(|p| p.0 == [0; 4]));
        for (i, j, p) in cut.enumerate_pixels() {
            if p[3] == 0 {
                assert_eq!(p.0, [0; 4]);
            }
            assert_eq!(p[3] as u16 + out[(x + i, y + j)][3] as u16, 177);
        }
        e.settings.opacity = 50;
        let mut half = base.clone();
        e.apply(&mut half, 10, 20, 80, 60);
        assert_eq!(half.pixels().map(|p| p[3]).min(), Some(88));
    }

    #[test]
    fn color_pop_and_spotlight_affect_surroundings_and_preserve_alpha() {
        let ctx = egui::Context::default();
        let mut base = photo();
        base[(0, 0)] = Rgba([0; 4]);
        base[(5, 5)][3] = 90;
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Pop).unwrap();
        e.shape = Shape::Ellipse;
        let mut pop = base.clone();
        e.apply(&mut pop, 20, 20, 60, 60);
        assert_eq!(pop[(50, 50)], base[(50, 50)]);
        for p in [pop[(5, 5)], pop[(20, 20)]] {
            assert_eq!(p[0], p[1]);
            assert_eq!(p[1], p[2]);
        }
        e.add_step(&ctx, Mode::Spotlight);
        let mut lit = base.clone();
        e.apply(&mut lit, 20, 20, 60, 60);
        assert!(lit[(5, 5)][0] < pop[(5, 5)][0]);
        assert!(lit[(50, 50)][0] > pop[(50, 50)][0]);
        assert!(lit.pixels().zip(base.pixels()).all(|(a, b)| a[3] == b[3]));
        assert_eq!(lit[(0, 0)], base[(0, 0)]);
    }

    #[test]
    fn clone_stamp_tracks_source_without_smearing_and_clips_to_mask() {
        let ctx = egui::Context::default();
        let base = photo();
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Stamp).unwrap();
        e.shape = Shape::Ellipse;
        e.sample_stamp(pos2(0.1, 0.1));
        assert!(!e.active());
        e.stamp_at(pos2(0.5, 0.5), true);
        e.stamp_at(pos2(0.75, 0.5), false);
        e.stamp_at(pos2(1., 0.5), false);
        e.sample_stamp(pos2(0.99, 0.99));
        e.stamp_at(pos2(0.5, 0.75), true);
        e.stamp_at(pos2(1., 1.), false);
        let mut out = base.clone();
        e.apply(&mut out, 20, 20, 60, 60);
        assert_eq!(out[(50, 50)], base[(10, 10)]);
        assert_eq!(out[(65, 50)], base[(25, 10)]);
        assert_eq!(out[(50, 65)], base[(99, 99)]);
        assert_eq!(out[(79, 79)], base[(79, 79)]);
        assert_eq!(out[(81, 50)], base[(81, 50)]);
        e.rotation = 90.;
        let mut rotated = base.clone();
        e.apply(&mut rotated, 20, 20, 60, 60);
        assert_eq!(rotated[(50, 65)], base[(10, 25)]);
    }
}
