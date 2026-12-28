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
        !self.insert() && !matches!(self, Self::Select | Self::Heal | Self::DodgeBurn)
    }

    pub(super) fn offered(self, full: bool) -> bool {
        // This is menu eligibility only. Older editable versions can still
        // render adjustments that are now offered only on a selection.
        if full {
            self.creative()
                || self == Self::DodgeBurn
                || matches!(
                    self,
                    Self::Color
                        | Self::Blur
                        | Self::Pixelate
                        | Self::Replace
                        | Self::Mono
                        | Self::Sharpen
                        | Self::Heal
                )
        } else {
            self != Self::Select && !self.insert()
        }
    }
}

const MAX_STEPS: usize = 64;

impl Stack {
    pub(super) fn valid(&self, current: Settings) -> bool {
        if self.index > self.others.len() || self.others.len() >= MAX_STEPS {
            return false;
        }
        let mut stamp = false;
        std::iter::once(&current).chain(&self.others).all(|s| {
            if (!self.others.is_empty() && !s.mode.stackable())
                || (s.disabled && s.mode == Mode::Select)
                || (s.mode == Mode::Stamp && std::mem::replace(&mut stamp, true))
            {
                return false;
            }

            (0..=100).contains(&s.opacity)
                && (0..=100).contains(&s.strength)
                && (0..=100).contains(&s.tolerance)
                && s.color.valid()
                && s.detail.valid()
                && s.range.valid()
                && (s.range.off() || s.mode.supports_range())
                && (-100..=100).contains(&s.shadows)
                && (-100..=100).contains(&s.highlights)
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
            Mode::Heal | Mode::DodgeBurn => self.brush.active(),
            Mode::Balance => s.from.is_some(),
            Mode::Grade | Mode::Hsl => !s.detail.neutral(),
            Mode::Stamp => self.stamp.active(),
            Mode::Color => !neutral_color(&s.color),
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
            || self.mode().creative()
            || self.mode() == Mode::DodgeBurn
            || !self.settings.range.off()
            || (self.healing() && self.brush.confined)
            || matches!(
                self.mode(),
                Mode::Transparent
                    | Mode::Stamp
                    | Mode::Spotlight
                    | Mode::Pop
                    | Mode::Color
                    | Mode::Sharpen
            )
    }

    pub(crate) fn color(&self) -> Adjustments {
        if self.mode() == Mode::Color {
            return self.settings.color;
        }
        self.steps()
            .find(|s| s.mode == Mode::Color)
            .map_or_else(Adjustments::default, |s| s.color)
    }

    pub(crate) fn pixel_detail(&self) -> bool {
        self.steps().any(|s| {
            self.enabled_step(s)
                && (matches!(
                    s.mode,
                    Mode::Sharpen | Mode::Dust | Mode::Smooth | Mode::Noise | Mode::Motion
                ) || (s.mode == Mode::Color && s.color.pixel_detail()))
        })
    }
    pub(crate) fn uses_range(&self) -> bool {
        !self.settings.range.off()
    }

    pub(crate) fn has_color(&self) -> bool {
        self.steps().any(|s| s.mode == Mode::Color)
    }

    // A render-only copy for the eyedropper. Exclude Replace Color itself
    // and later adjustments, even when re-sampling an existing replacement.
    pub(crate) fn before_picker(&self) -> Option<Self> {
        let (&last, earlier) = self.stack.others[..self.stack.index].split_last()?;
        let mut input = self.clone();
        input.settings = last;
        input.stack.others = earlier.to_vec();
        input.stack.index = earlier.len();
        input.picking = false;
        Some(input)
    }

    fn color_prefix(&self) -> impl Iterator<Item = Settings> + '_ {
        self.steps()
            .take(if self.mode() == Mode::Color {
                self.stack.index
            } else {
                self.steps()
                    .position(|s| s.mode == Mode::Color)
                    .unwrap_or(usize::MAX)
            })
            .filter(|s| self.enabled_step(*s))
    }

    pub(crate) fn same_color_input(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.source, &other.source)
            && self.shape == other.shape
            && self.mask == other.mask
            && self.rotation == other.rotation
            && self.feather == other.feather
            && self.settings.range == other.settings.range
            && self.color_prefix().eq(other.color_prefix())
            && (!self.color_prefix().any(|s| s.mode == Mode::Stamp) || self.stamp == other.stamp)
    }

    pub(crate) fn select_color(&mut self, ctx: &egui::Context) {
        self.stop_picking();
        if self.mode() == Mode::Color {
            return;
        }
        let index = self.steps().position(|s| s.mode == Mode::Color);
        if let Some(i) = index {
            if i != self.stack.index {
                self.select_step(ctx, i);
            }
        } else if self.mode() == Mode::Select {
            self.quick_tool(ctx, Mode::Color);
        } else {
            self.add_step(ctx, Mode::Color);
        }
    }

    pub(crate) fn set_color(&mut self, ctx: &egui::Context, values: Adjustments) {
        self.select_color(ctx);
        if self.mode() == Mode::Color {
            self.change(
                ctx,
                Settings {
                    color: values,
                    ..self.settings
                },
            );
        }
    }

    // A full, unmasked step can be sampled directly by the magnifier. The
    // caller also verifies that this area's bounds are the whole image.
    pub(crate) fn plain_color(&self) -> Option<Adjustments> {
        (self.mode() == Mode::Color
            && !self.stacked()
            && self.active()
            && self.settings.opacity == 100
            && self.settings.range.off()
            && self.shape == Shape::Rectangle
            && self.feather == 0
            && self.rotation == 0.
            && self.mask.empty())
        .then_some(self.settings.color)
    }

    fn color_frame(&self, image: &RgbaImage, rect: Rect) -> Option<Placement> {
        let size = [image.width(), image.height()];
        let crate::crop::CropAction::Apply {
            x,
            y,
            width,
            height,
        } = crate::crop::pixel_bounds(rect, size)?
        else {
            return None;
        };
        Some(Placement::new([x, y, width, height], self.rotation, size))
    }

    // Replay only the preceding steps so an automatic adjustment never
    // analyses its own result, or a later adjustment in the stack.
    pub(crate) fn color_input(&self, image: &mut RgbaImage, rect: Rect) {
        let Some(frame) = self.color_frame(image, rect) else {
            return;
        };
        let mut mask = None;
        for step in self.color_prefix() {
            let coverage = mask.get_or_insert_with(|| self.coverage(&frame));
            self.apply_step(image, &frame, coverage, step, true);
        }
    }

    // Keep the image coordinates for the clipping overlay, with the same
    // opacity mask as Apply. Fully excluded pixels contribute no statistics.
    pub(crate) fn color_sample(&self, image: &RgbaImage, rect: Rect) -> RgbaImage {
        let mut sample = RgbaImage::new(image.width(), image.height());
        let Some(frame) = self.color_frame(image, rect) else {
            return sample;
        };
        let [x, y, w, h] = frame.bounds;
        let mut mask = self.coverage(&frame);
        if !self.settings.range.off() {
            mask = mask.restrict(&frame, image, self.settings.range);
        }
        for j in 0..h {
            for i in 0..w {
                let mut p = image[(x + i, y + j)];
                p[3] = ((u32::from(p[3]) * u32::from(mask.at(i, j)) + 127) / 255) as u8;
                if p[3] != 0 {
                    sample[(x + i, y + j)] = p;
                }
            }
        }
        sample
    }

    // Preserve the original range for both histograms and clipping warnings.
    // A brightened shadow should not disappear from the after view.
    pub(crate) fn guide_output(rendered: &RgbaImage, input: &RgbaImage) -> RgbaImage {
        let mut result = rendered.clone();
        for (out, selected) in result.pixels_mut().zip(input.pixels()) {
            out[3] = out[3].min(selected[3]);
        }
        result
    }

    // Copy only portable parameters. Pasting appends after the last existing
    // step, without replacing the receiving area's geometry, eraser or feather.
    pub(crate) fn can_paste_stack(&self, effects: &Effects, full: bool) -> bool {
        (self.mode() == Mode::Select || self.mode().stackable())
            && self.stack.others.len()
                + usize::from(self.mode() != Mode::Select)
                + effects.1.others.len()
                < MAX_STEPS
            && effects.valid()
            && std::iter::once(&effects.0)
                .chain(&effects.1.others)
                .all(|s| s.mode.offered(full))
    }
    pub(crate) fn append_stack(&mut self, ctx: &egui::Context, effects: &Effects, full: bool) {
        if !self.can_paste_stack(effects, full) {
            return;
        }
        let mut list = if self.mode() == Mode::Select {
            vec![]
        } else {
            self.steps().collect()
        };
        let (before, after) = effects.1.others.split_at(effects.1.index);
        list.extend_from_slice(before);
        let active = list.len();
        list.push(effects.0);
        list.extend_from_slice(after);
        self.update_steps(ctx, list, active);
    }

    pub(crate) fn requires_48(&self) -> bool {
        let mut seen = Vec::new();
        self.steps().any(|s| {
            let advanced = s.mode.creative()
                || s.mode == Mode::DodgeBurn
                || !s.range.off()
                || seen.contains(&s.mode);
            seen.push(s.mode);
            advanced
        })
    }
    pub(crate) fn current_step(&self) -> usize {
        self.stack.index
    }

    fn can_append(&self, mode: Mode) -> bool {
        self.mode().stackable()
            && mode.stackable()
            && self.stack.others.len() + 1 < MAX_STEPS
            && (mode != Mode::Stamp || !self.steps().any(|s| s.mode == mode))
    }

    pub(crate) fn add_step(&mut self, ctx: &egui::Context, mode: Mode) {
        if !self.can_append(mode) {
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

    pub(crate) fn step_hidden(&self, index: usize) -> bool {
        self.steps().nth(index).is_some_and(|s| s.disabled)
    }
    pub(crate) fn flip_step(&mut self, index: usize) {
        let active = self.stack.index;
        if index == active {
            self.settings.disabled = !self.settings.disabled;
        } else if let Some(s) =
            self.stack
                .others
                .get_mut(if index < active { index } else { index - 1 })
        {
            s.disabled = !s.disabled;
        }
    }

    pub(crate) fn select_step(&mut self, ctx: &egui::Context, index: usize) {
        if index == self.stack.index {
            return;
        }
        let list = self.steps().collect();
        self.update_steps(ctx, list, index);
    }

    // Use the same sequence as apply_ordered. Omit tools still waiting for
    // input, but keep disabled effects addressable in their original slots.
    fn recorded_steps(&self) -> impl Iterator<Item = (usize, Settings)> + '_ {
        self.steps().enumerate().filter(|(_, s)| {
            s.disabled
                || self.enabled_step(Settings { opacity: 100, ..*s })
                || (s.mode.insert() && self.overlay().is_some())
        })
    }

    pub(crate) fn inventory(&self) -> impl Iterator<Item = (usize, Mode, bool)> + '_ {
        self.recorded_steps().map(|(index, s)| {
            let enabled =
                self.enabled_step(s) && (!self.shape.empty() || self.unrestricted_healing());
            (index, s.mode, enabled)
        })
    }

    // The panel omits unfinished tools, so adjacent rows need not have
    // consecutive stack indices. Never cross the bounds of this effect.
    fn inventory_neighbors(&self, index: usize) -> Option<(Option<usize>, Option<usize>)> {
        let mut rows = self.recorded_steps().map(|(i, _)| i);
        let mut previous = None;
        while let Some(i) = rows.next() {
            if i == index {
                return Some((previous, rows.next()));
            }
            previous = Some(i);
        }
        None
    }

    pub(crate) fn move_inventory_step(
        &mut self,
        ctx: &egui::Context,
        index: usize,
        up: bool,
    ) -> bool {
        let Some(dest) = self
            .inventory_neighbors(index)
            .and_then(|(prev, next)| if up { prev } else { next })
        else {
            return false;
        };
        self.move_inventory_step_to(ctx, index, dest)
    }

    // Move through visible rows in a single transaction. Unfinished tools
    // (e.g. a color replacement waiting for a sample) keep their exact slots.
    pub(crate) fn move_inventory_step_to(
        &mut self,
        ctx: &egui::Context,
        index: usize,
        dest: usize,
    ) -> bool {
        let rows: Vec<_> = self.recorded_steps().map(|(i, _)| i).collect();
        let (Ok(from), Ok(to)) = (rows.binary_search(&index), rows.binary_search(&dest)) else {
            return false;
        };
        if from == to {
            return false;
        }
        let mut list: Vec<_> = self.steps().collect();
        if from < to {
            for pair in rows[from..=to].windows(2) {
                list.swap(pair[0], pair[1]);
            }
        } else {
            for pair in rows[to..=from].windows(2).rev() {
                list.swap(pair[0], pair[1]);
            }
        }
        self.update_steps(ctx, list, dest);
        true
    }

    pub(crate) fn delete_inventory_step(&mut self, ctx: &egui::Context, index: usize) -> bool {
        let Some((previous, next)) = self.inventory_neighbors(index) else {
            return false;
        };
        if let Some(neighbor) = next.or(previous) {
            let mut list: Vec<_> = self.steps().collect();
            list.remove(index);
            self.update_steps(ctx, list, neighbor - usize::from(neighbor > index));
        } else {
            // A lone insert or brush owns data outside Settings. Clear that
            // too, retaining the selection, mask, rotation and feather.
            self.split_selection();
        }
        true
    }

    // Use the row's stored colors even when another step is selected.
    pub(crate) fn inventory_replacement(&self, index: usize) -> Option<([u8; 3], [u8; 3], u8)> {
        let s = self.steps().nth(index)?;
        if s.mode != Mode::Replace {
            return None;
        }
        Some((s.from?, s.target, u8::try_from(s.tolerance).ok()?))
    }

    pub(crate) fn inventory_note(&self, index: usize) -> Option<String> {
        let s = self.steps().nth(index)?;
        let hex = |[r, g, b]: [u8; 3]| format!("#{r:02X}{g:02X}{b:02X}");
        let note = match s.mode {
            Mode::Color => Some(s.color.inventory_note()),
            Mode::Replace => Some(format!(
                "{} → {} · {} {}%",
                hex(s.from?),
                hex(s.target),
                tr("Tolerance"),
                s.tolerance
            )),
            Mode::Fill => Some(hex(s.fill)),
            Mode::Hsl | Mode::Grade => s.color_summary(),
            Mode::Duotone => Some(format!("{} → {}", hex(s.fill), hex(s.target))),
            Mode::Balance => s.from.map(|c| format!("{} · {}%", hex(c), s.strength)),
            Mode::Motion => Some(format!("{}° · {}%", s.detail.angle, s.strength)),
            Mode::Dust
            | Mode::Noise
            | Mode::Smooth
            | Mode::RedEye
            | Mode::DodgeBurn
            | Mode::Blur
            | Mode::Pixelate
            | Mode::Sharpen
            | Mode::Spotlight => Some(format!("{} {}%", tr("Strength"), s.strength)),
            _ => None,
        };
        if s.range.off() {
            note
        } else {
            let mask = tr("Range mask");
            Some(note.map_or_else(|| mask.to_owned(), |s| format!("{mask} · {s}")))
        }
    }

    // Opening the color controls can append a neutral step to an existing
    // stack. Only committed settings, including disabled ones, count here.
    pub(crate) fn same_adjustments(&self, other: &Self) -> bool {
        self.recorded_steps()
            .map(|(_, s)| s)
            .eq(other.recorded_steps().map(|(_, s)| s))
            && self.same_placement_and_content(other)
    }

    pub(crate) fn stacked(&self) -> bool {
        !self.stack.others.is_empty()
    }

    // Inserts and healing have their own placement and editing controls.
    // Keep the existing stack in place and start the new tool on a copy of
    // its selection. Only split once the insert/tool choice is confirmed.
    pub(crate) fn separate_stack(&mut self) -> Option<Self> {
        if !(self.stacked() || (self.mode() == Mode::Color && self.active())) {
            return None;
        }
        Some(self.split_selection())
    }

    pub(super) fn split_selection(&mut self) -> Self {
        let mut next = self.fresh();
        next.shape = self.shape.clone();
        next.rotation = self.rotation;
        next.feather = self.feather;
        next.mask = self.mask.clone();
        std::mem::replace(self, next)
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

    pub(super) fn adjustment_modes(
        &self,
        full: bool,
        adding: bool,
    ) -> impl Iterator<Item = Mode> + '_ {
        TOOLS
            .into_iter()
            .map(|(mode, _, _)| mode)
            .filter(move |mode| mode.offered(full) && (!adding || self.can_append(*mode)))
    }

    pub(crate) fn can_add_step(&self, full: bool) -> bool {
        self.adjustment_modes(full, true).next().is_some()
    }

    pub(super) fn adjustment_controls(&mut self, ui: &mut egui::Ui) {
        // Keep a single replacement visible so a reopened project can
        // compare, disable or remove it without changing the two swatches.
        if self.stack.others.is_empty()
            && !self.settings.disabled
            && !(self.settings.mode == Mode::Replace && self.settings.from.is_some())
        {
            return;
        }
        let mut list: Vec<_> = self.steps().collect();
        let mut index = self.stack.index;
        let mut remove = None;
        let mut movement = None;
        let mut changed = false;
        ui.separator();
        let count = list.len();
        let modes: Vec<_> = list.iter().map(|s| s.mode).collect();
        for (i, s) in list.iter_mut().enumerate() {
            ui.push_id(("adjustment", i), |ui| {
                ui.horizontal(|ui| {
                    let (icon, key) = s.mode.tool();
                    let repeated = modes.iter().filter(|m| **m == s.mode).nth(1).is_some();
                    let numbered;
                    let label = if repeated {
                        let n = 1 + modes[..i].iter().filter(|m| **m == s.mode).count();
                        numbered = format!("{n} · {}", tr(key));
                        &numbered
                    } else {
                        tr(key)
                    };
                    // Differentiate row actions from the area strip and other steps.
                    let command = |key: &str| format!("{} · {}", tr(key), label);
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
                            .add(ActionButton::row(icon, label).toggle(i == index))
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
    pub(super) fn apply_color(self, image: &mut RgbaImage, frame: &Placement, mask: &Coverage) {
        let [x, y, w, h] = frame.bounds;
        let region = frame.color_region(image.dimensions());
        // Keep the full image coordinate system for grain, glow and dehaze.
        // Delay writing a band until the next is computed, so all neighbours
        // (including clarity's maximum radius of 128) are still original.
        let rows = (256 * 1024 / w.max(1)).max(128);
        // Measure the complete masked input before committing any bands.
        let mut maps = self
            .color
            .selection_maps(image, frame.bounds, |i, j| mask.at(i, j));
        let mut pending = None;
        let commit = |image: &mut RgbaImage, (offset, band): (u32, RgbaImage)| {
            if self.opacity == 100 && matches!(mask, Coverage::Full) && w == image.width() {
                if band.dimensions() == image.dimensions() {
                    *image = band;
                } else {
                    let start = (y + offset) as usize * w as usize * 4;
                    let bytes = band.as_raw();
                    image.as_mut()[start..start + bytes.len()].copy_from_slice(bytes);
                }
                return;
            }
            for (i, j, &pixel) in band.enumerate_pixels() {
                let dst = &mut image[(x + i, y + offset + j)];
                *dst = blend(*dst, pixel, self.weight(mask.at(i, offset + j)));
            }
        };
        for offset in (0..h).step_by(rows as usize) {
            let bounds = [x, y + offset, w, (h - offset).min(rows)];
            let band = self.color.render_patch(image, region, bounds, &mut maps);
            if let Some(previous) = pending.replace((offset, band)) {
                commit(image, previous);
            }
        }
        if let Some(last) = pending {
            commit(image, last);
        }
    }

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
    fn full_color_matches_all_global_controls_across_three_render_bands() {
        let ctx = egui::Context::default();
        let base = RgbaImage::from_fn(1024, 520, |x, y| {
            Rgba([x as u8, y as u8, (x ^ y) as u8, (x + y) as u8])
        });
        let recipe: Adjustments = serde_json::from_value(serde_json::json!({
            "exposure": 18, "whites": 17, "blacks": -13, "clarity": 80, "vignette": 41,
            "dehaze": 12, "brightness": -10, "contrast": 19, "shadows": 25, "highlights": -42,
            "warmth": 23, "saturation": -27, "tint": 20, "vibrance": 35, "sharpness": 42,
            "denoise": 65, "grain": 37, "glow": 58, "split_tone": 61,
            "equalize": 64, "mixer": {"rgb": [[95, 10, -5], [0, 100, 0], [20, 0, 80]]}
        }))
        .unwrap();
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Select).unwrap();
        e.set_color(&ctx, recipe);
        assert_eq!(e.plain_color(), Some(recipe));
        assert!(e.composite() && e.has_color());
        let expected = recipe.render(&base);
        let mut out = base.clone();
        e.apply(&mut out, 0, 0, 1024, 520);
        for (x, y, p) in out.enumerate_pixels() {
            assert_eq!(*p, expected[(x, y)], "{x},{y}");
        }
    }

    #[test]
    fn equalization_follows_the_current_selection_including_holes_and_feather() {
        let ctx = egui::Context::default();
        let base = RgbaImage::from_fn(96, 64, |x, y| {
            let tone = if !(16..80).contains(&x) {
                0
            } else if (32..64).contains(&x) && (16..48).contains(&y) {
                255
            } else if x < 48 {
                80
            } else {
                160
            };
            Rgba([tone, tone, tone, 255])
        });
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Color).unwrap();
        e.set_color(&ctx, serde_json::from_str(r#"{"equalize":100}"#).unwrap());
        let ring = |a, b| vec![pos2(a, a), pos2(b, a), pos2(b, b), pos2(a, b)];
        e.shape = Shape::Combined(vec![ring(0., 1.), ring(0.25, 0.75)].into());
        e.feather = 25;
        let mut out = base.clone();
        e.apply(&mut out, 16, 0, 64, 64);
        assert_eq!(out[(8, 32)], base[(8, 32)]);
        assert_eq!(out[(48, 32)], base[(48, 32)]);
        assert_eq!((out[(24, 32)][0], out[(72, 32)][0]), (0, 255));
        assert!((1..80).contains(&out[(16, 32)][0]));

        // Filling the hole brings white into the histogram. The right strip
        // now falls between the darkest and brightest tones.
        e.shape = Shape::Rectangle;
        let mut filled = base.clone();
        e.apply(&mut filled, 16, 0, 64, 64);
        assert!((1..255).contains(&filled[(72, 32)][0]));
    }

    #[test]
    fn color_analysis_uses_only_preceding_steps_and_the_true_selection() {
        let ctx = egui::Context::default();
        let base = photo();
        let rect = Rect::from_min_max(pos2(0.2, 0.1), pos2(0.8, 0.9));
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Mono).unwrap();
        e.shape = Shape::Ellipse;
        e.rotation = 25.;
        e.feather = 20;
        e.mask.gradient = Some(90);
        e.mask.dab(pos2(0.6, 0.4), 15);
        let mut expected = base.clone();
        e.apply(&mut expected, 20, 10, 60, 80);
        e.select_color(&ctx);
        let before = e.clone();
        let recipe = Adjustments::filters()[2].1;
        e.set_color(&ctx, recipe);
        e.choose_tool(&ctx, Mode::Fill, false);
        assert_eq!(e.steps().count(), 3);
        assert!(e.same_color_input(&before));
        assert_eq!(e.color(), recipe);
        assert!(e.plain_color().is_none());
        let mut input = base.clone();
        e.color_input(&mut input, rect);
        assert_eq!(input, expected);
        let sample = e.color_sample(&input, rect);
        let (cut, [x, y, w, h]) = e.extract(&input, [20, 10, 60, 80]);
        assert_eq!(sample.dimensions(), base.dimensions());
        assert_eq!(imageops::crop_imm(&sample, x, y, w, h).to_image(), cut);
        assert_eq!(sample[(0, 0)], Rgba([0; 4]));
        assert!((1..255).contains(&sample[(50, 50)][3]));
        let mut other = e.clone();
        other.stack.others[0].disabled = true;
        assert!(!e.same_color_input(&other));
        other = e.clone();
        other.mask.gradient = None;
        assert!(!e.same_color_input(&other));
    }

    #[test]
    fn color_recipes_round_trip_old_and_new_and_reject_invalid_detail() {
        let ctx = egui::Context::default();
        let base = photo();
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Color).unwrap();
        let values = [10, 50, -37, 8, -11];
        let mut old = serde_json::to_value(e.save_effect().0).unwrap();
        old["settings"]["local"] = serde_json::json!(values);
        let restored = e
            .restore_effect(&ctx, serde_json::from_value(old.clone()).unwrap(), None)
            .unwrap();
        assert_eq!(restored.color(), Adjustments::local(values));
        old["settings"]["local"] = serde_json::json!([3, 2, 1]);
        assert!(serde_json::from_value::<SavedEffect>(old).is_err());
        for (_, recipe) in Adjustments::presets()
            .into_iter()
            .chain(Adjustments::filters())
        {
            e.set_color(&ctx, recipe);
            let json = serde_json::to_vec(&e.save_effect().0).unwrap();
            let restored = e
                .restore_effect(&ctx, serde_json::from_slice(&json).unwrap(), None)
                .unwrap();
            assert_eq!(restored.color(), recipe);
            let mut output = base.clone();
            restored.apply(&mut output, 0, 0, 100, 100);
            assert_eq!(output, recipe.render(&base));
        }
        let mut invalid = serde_json::to_value(e.save_effect().0).unwrap();
        invalid["settings"]["color"]["denoise"] = serde_json::json!(101);
        assert!(
            e.restore_effect(&ctx, serde_json::from_value(invalid).unwrap(), None)
                .is_err()
        );
    }

    #[test]
    fn selection_vignette_uses_its_own_center_and_color_respects_holes() {
        let ctx = egui::Context::default();
        let base = RgbaImage::from_pixel(160, 120, Rgba([190, 120, 25, 195]));
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Color).unwrap();
        let values = serde_json::from_value(serde_json::json!({"vignette": 100})).unwrap();
        e.set_color(&ctx, values);
        let mut out = base.clone();
        e.apply(&mut out, 0, 0, 64, 72);
        assert_eq!(out[(32, 36)], base[(32, 36)]);
        assert!(out[(0, 0)][0] < base[(0, 0)][0]);
        assert_eq!(out[(0, 0)], out[(63, 71)]);
        assert_eq!(out[(65, 37)], base[(65, 37)]);
        let ring = |a, b| vec![pos2(a, a), pos2(b, a), pos2(b, b), pos2(a, b)];
        e.shape = Shape::Combined(vec![ring(0., 1.), ring(0.25, 0.75)].into());
        e.set_color(&ctx, Adjustments::filters()[3].1);
        e.apply(&mut out, 0, 0, 64, 72);
        assert_eq!(out[(32, 36)], base[(32, 36)]);
        assert_eq!(out[(65, 37)], base[(65, 37)]);
        assert_eq!(out[(2, 3)][3], 195);
    }

    #[test]
    fn add_adjustment_allows_repeats_and_respects_the_target_and_brush_state() {
        let ctx = egui::Context::default();
        let mut e = RegionEffect::new(&ctx, &photo(), 0., Mode::Blur).unwrap();
        e.add_step(&ctx, Mode::Mono);
        let choices = |e: &RegionEffect, full| {
            e.adjustment_modes(full, true)
                .map(|mode| mode.tool().1)
                .collect::<Vec<_>>()
        };
        for full in [true, false] {
            let names = choices(&e, full);
            for label in [
                "Blur",
                "Black & White",
                "Light & Color",
                "Motion Blur",
                "Selective Color",
                "Color Grading",
                "Sharpen",
            ] {
                assert!(names.contains(&label), "{label}");
            }
            for label in ["Solid Fill", "Clone Stamp", "Color Pop", "Make Transparent"] {
                assert_eq!(names.contains(&label), !full);
            }
            for label in ["Dodge & Burn", "Healing Brush", "Add Text"] {
                assert!(!names.contains(&label));
            }
        }
        e.add_step(&ctx, Mode::Stamp);
        assert!(!choices(&e, false).contains(&"Clone Stamp"));
        for _ in 0..MAX_STEPS {
            e.add_step(&ctx, Mode::Blur);
        }
        assert_eq!(e.steps().count(), MAX_STEPS);
        assert!(!e.can_add_step(true) && !e.can_add_step(false));
    }

    #[test]
    fn full_tool_switching_keeps_existing_settings_and_retains_them_for_healing() {
        let ctx = egui::Context::default();
        let mut blank = RegionEffect::new(&ctx, &photo(), 0., Mode::Select).unwrap();
        let original = blank.preserve_for_tool(Mode::Heal, true).unwrap();
        blank.choose_tool(&ctx, Mode::Heal, true);
        assert!(blank.healing() && original.mode() == Mode::Select);
        let mut e = RegionEffect::new(&ctx, &photo(), 0., Mode::Blur).unwrap();
        e.choose_tool(&ctx, Mode::Mono, true);
        e.choose_tool(&ctx, Mode::Color, true);
        let values = Adjustments::filters()[0].1;
        e.set_color(&ctx, values);
        e.choose_tool(&ctx, Mode::Sharpen, true);
        e.choose_tool(&ctx, Mode::Color, true);
        assert_eq!(e.color(), values);
        assert_eq!(e.steps().count(), 4);
        assert_eq!(e.stack.index, 2);
        assert!(e.plain_color().is_none());
        let saved = e.preserve_for_tool(Mode::Heal, true).unwrap();
        e.choose_tool(&ctx, Mode::Heal, true);
        assert!(e.healing() && !e.active());
        assert_eq!(saved.color(), values);
        assert_eq!(saved.steps().count(), 4);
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
    fn inventory_swatches_follow_the_replacement_step_and_keep_the_full_note() {
        let ctx = egui::Context::default();
        let mut e = RegionEffect::new(&ctx, &photo(), 0., Mode::Replace).unwrap();
        assert_eq!(e.inventory_replacement(0), None);
        e.settings.from = Some([182, 63, 154]);
        e.settings.target = [54, 126, 228];
        e.settings.tolerance = 27;
        e.settings.disabled = true;
        e.add_step(&ctx, Mode::Sharpen);
        let expected = Some(([182, 63, 154], [54, 126, 228], 27));
        assert_eq!(e.inventory_replacement(0), expected);
        assert_eq!(e.inventory_replacement(1), None);
        assert_eq!(e.inventory_replacement(2), None);
        assert!(e.move_inventory_step(&ctx, 0, false));
        assert_eq!(e.inventory_replacement(0), None);
        assert_eq!(e.inventory_replacement(1), expected);
        assert_eq!(
            e.inventory_note(1),
            Some(format!("#B63F9A → #367EE4 · {} 27%", tr("Tolerance")))
        );
    }

    #[test]
    fn inventory_moves_and_deletes_only_recorded_steps_in_this_effect() {
        let ctx = egui::Context::default();
        let base = photo();
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Fill).unwrap();
        e.settings.fill = [200, 50, 20];
        e.add_step(&ctx, Mode::Color); // no input yet
        e.add_step(&ctx, Mode::Mono);
        e.add_step(&ctx, Mode::Sharpen);
        e.settings.disabled = true;
        e.add_step(&ctx, Mode::Replace); // waiting for a sample
        let rows = |effect: &RegionEffect| {
            effect
                .inventory()
                .map(|(i, mode, enabled)| (i, mode.tool().1, enabled))
                .collect::<Vec<_>>()
        };
        let before = e.clone();
        assert_eq!(
            rows(&e),
            [
                (0, "Solid Fill", true),
                (2, "Black & White", true),
                (3, "Sharpen", false)
            ]
        );
        // A long drag moves only recorded settings. Neutral Color and
        // incomplete Replace remain in the same slots until they get input.
        assert!(!e.move_inventory_step_to(&ctx, 0, 4));
        assert!(!e.move_inventory_step_to(&ctx, 1, 2));
        assert!(!e.move_inventory_step_to(&ctx, 0, 0));
        assert!(e.move_inventory_step_to(&ctx, 0, 3));
        assert_eq!(
            rows(&e),
            [
                (0, "Black & White", true),
                (2, "Sharpen", false),
                (3, "Solid Fill", true)
            ]
        );
        assert!(e.move_inventory_step_to(&ctx, 3, 0));
        assert!(e.same_edit(&before));
        assert!(!e.move_inventory_step(&ctx, 0, true));
        assert!(!e.move_inventory_step(&ctx, 3, false));
        assert!(!e.move_inventory_step(&ctx, 1, false));
        assert!(!e.delete_inventory_step(&ctx, 4));
        assert!(!e.delete_inventory_step(&ctx, usize::MAX));
        assert!(e.same_edit(&before));
        assert!(e.move_inventory_step(&ctx, 2, true));
        assert!(e.mode() == Mode::Mono && e.stack.index == 0);
        let mut out = base.clone();
        e.apply(&mut out, 10, 10, 80, 80);
        assert_eq!(out[(50, 50)], Rgba([200, 50, 20, 255]));
        assert_eq!(out[(0, 0)], base[(0, 0)]);
        let restored = e.restore_effect(&ctx, e.save_effect().0, None).unwrap();
        assert!(e.same_edit(&restored));
        assert!(e.move_inventory_step(&ctx, 0, false));
        assert!(e.same_edit(&before));
        assert!(e.delete_inventory_step(&ctx, 2));
        assert!(e.mode() == Mode::Sharpen && e.settings.disabled);
        assert_eq!(rows(&e), [(0, "Solid Fill", true), (2, "Sharpen", false)]);
        assert!(e.delete_inventory_step(&ctx, 2));
        assert!(e.mode() == Mode::Fill);
        assert!(e.delete_inventory_step(&ctx, 0));
        assert!(e.mode() == Mode::Select && !e.active() && !e.stacked() && !e.picking());
        assert!(rows(&e).is_empty());
        assert!(!e.delete_inventory_step(&ctx, 0));
    }

    #[test]
    fn deleting_a_standalone_inventory_item_keeps_geometry_and_clears_its_content() {
        let ctx = egui::Context::default();
        let mut e = RegionEffect::new(&ctx, &photo(), 0., Mode::Select).unwrap();
        e.shape = Shape::Ellipse;
        e.rotation = 37.;
        e.feather = 12;
        e.mask.dab(pos2(0.3, 0.4), 12);
        let blank = e.clone();
        assert!(e.paste(&ctx, Ok(photo())));
        assert!(e.delete_inventory_step(&ctx, 0));
        assert!(e.same_edit(&blank) && e.save_effect().1.is_none());
        e.quick_tool(&ctx, Mode::Heal);
        e.stroke(pos2(0.6, 0.6), true);
        assert!(e.delete_inventory_step(&ctx, 0));
        assert!(e.same_edit(&blank));
    }

    #[test]
    fn same_selection_order_visibility_replacement_and_saved_settings() {
        let ctx = egui::Context::default();
        let base = photo();
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Fill).unwrap();
        e.settings.fill = [200, 50, 20];
        e.shape = Shape::Ellipse;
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
            e.settings.color = Adjustments::local([0, 45, 0, 0, 0]);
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
                others: vec![e.settings; MAX_STEPS],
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
