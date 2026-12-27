//! Optional output-channel controls shared by full-image and selected-area edits.
use crate::{
    i18n::tr,
    theme,
    viewer::panel_ui::{ActionButton, Glyph},
};
use eframe::egui::{self, Color32, RichText, Ui, vec2};
use serde::{Deserialize, Deserializer, Serialize, de};

type Row = [i16; 3];
const RGB: [Row; 3] = [[100, 0, 0], [0, 100, 0], [0, 0, 100]];
const MONO: Row = [21, 72, 7];
const CHANNELS: [&str; 3] = ["Red", "Green", "Blue"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Mixer {
    rgb: [Row; 3],
    // Keep the color mix intact while editing the monochrome output.
    #[serde(skip_serializing_if = "Option::is_none")]
    monochrome: Option<Row>,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            rgb: RGB,
            monochrome: None,
        }
    }
}

impl<'de> Deserialize<'de> for Mixer {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Input {
            rgb: Option<[Row; 3]>,
            monochrome: Option<Row>,
        }
        let input = Input::deserialize(deserializer)?;
        let mixer = Self {
            rgb: input.rgb.unwrap_or(RGB),
            monochrome: input.monochrome,
        };
        if !mixer.valid() {
            return Err(de::Error::custom("Invalid channel mixer percentage"));
        }
        Ok(mixer)
    }
}

impl Mixer {
    pub(super) fn is_identity(&self) -> bool {
        self.monochrome.is_none() && self.rgb == RGB
    }

    pub(super) fn valid(self) -> bool {
        self.rgb
            .iter()
            .chain(&self.monochrome)
            .flatten()
            .all(|weight| (-200..=200).contains(weight))
    }

    pub(super) fn at_strength(self, percent: i32) -> Self {
        if percent >= 100 {
            return self;
        }
        let mut blend = Self::default();
        if percent <= 0 {
            return blend;
        }
        // Intermediate strengths of a monochrome preset are still in color.
        // Materialize all three output rows so the sliders show the actual mix.
        for (output, target) in blend.rgb.iter_mut().zip(self.rgb) {
            // Carry fractional percentages across the row. A neutral grey
            // must stay neutral when blending two rows that both total 100%.
            let mut carry = 50;
            for (weight, goal) in output.iter_mut().zip(self.monochrome.unwrap_or(target)) {
                let delta = i32::from(goal - *weight) * percent + carry;
                *weight += delta.div_euclid(100) as i16;
                carry = delta.rem_euclid(100);
            }
        }
        blend
    }

    #[inline]
    pub(super) fn apply(self, rgb: [f32; 3]) -> [f32; 3] {
        if self.is_identity() {
            return rgb;
        }
        // Always read from the same input. Preserve headroom for later
        // adjustments and leave clipping to the final conversion to bytes.
        let mix = |[r, g, b]: Row| {
            (f32::from(r) * rgb[0] + f32::from(g) * rgb[1] + f32::from(b) * rgb[2]) / 100.
        };
        if let Some(mono) = self.monochrome {
            return [mix(mono); 3];
        }
        std::array::from_fn(|i| {
            if self.rgb[i] == RGB[i] {
                rgb[i]
            } else {
                mix(self.rgb[i])
            }
        })
    }
}

#[derive(Default)]
pub(super) struct Editor {
    open: bool,
    output: usize,
}

impl Editor {
    pub(super) fn show(&mut self, ui: &mut Ui, mixer: &mut Mixer) {
        ui.horizontal(|ui| {
            let reset = ActionButton::new(Glyph::Refresh, "Reset Channel Mixer").compact(true);
            let width = ui.available_width() - reset.width(ui) - ui.spacing().item_spacing.x;
            let header = ActionButton::row(Glyph::Color, tr("Channel Mixer"))
                .dropdown()
                .toggle(self.open)
                .active(self.open || !mixer.is_identity());
            if ui.add_sized(vec2(width, 30.), header).clicked() {
                self.open = !self.open;
            }
            if ui.add_enabled(!mixer.is_identity(), reset).clicked() {
                *mixer = Mixer::default();
                self.output = 0;
            }
        });
        if !self.open {
            return;
        }
        ui.horizontal(|ui| {
            let width = ui.available_width() - ui.spacing().item_spacing.x;
            let title = tr("Output channel");
            let size = theme::caption_size(ui, title, 12., width * 0.43);
            ui.add_sized(
                vec2(width * 0.43, 30.),
                egui::Label::new(RichText::new(title).size(size)).truncate(),
            );
            let mono = mixer.monochrome.is_some();
            let button = ActionButton::row(Glyph::Greyscale, tr("Monochrome")).toggle(mono);
            if ui.add(button).clicked() {
                mixer.monochrome = (!mono).then_some(MONO);
            }
        });
        if mixer.monochrome.is_none() {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.;
                for (i, channel) in CHANNELS.iter().enumerate() {
                    let name = tr(channel);
                    let size = theme::caption_size(ui, name, 12., width - 12.);
                    let button =
                        egui::Button::selectable(self.output == i, RichText::new(name).size(size))
                            .truncate();
                    if ui.add_sized(vec2(width, 26.), button).clicked() {
                        self.output = i;
                    }
                }
            });
        }
        let neutral = if mixer.monochrome.is_some() {
            MONO
        } else {
            RGB[self.output]
        };
        let row = mixer
            .monochrome
            .as_mut()
            .unwrap_or(&mut mixer.rgb[self.output]);
        for (i, weight) in row.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let name = tr(CHANNELS[i]);
                let size = theme::caption_size(ui, name, 12., 56.);
                let label = ui.add_sized(
                    vec2(56., 24.),
                    egui::Label::new(RichText::new(name).size(size)).truncate(),
                );
                let color = [
                    Color32::from_rgb(208, 74, 72),
                    Color32::from_rgb(31, 155, 100),
                    Color32::from_rgb(60, 130, 215),
                ][i];
                let ink = ui.visuals().text_color();
                ui.visuals_mut().selection.stroke.color = color.lerp_to_gamma(ink, 0.2);
                let width = (ui.available_width() - ui.spacing().item_spacing.x - 60.).max(45.);
                let slider = theme::adjustment_slider(
                    ui,
                    egui::Slider::new(weight, -200..=200).show_value(false),
                    width,
                )
                .labelled_by(label.id);
                if theme::repeat_click(ui, &label) || theme::repeat_click(ui, &slider) {
                    *weight = neutral[i];
                }
                ui.spacing_mut().interact_size.x = 60.;
                ui.add(egui::DragValue::new(weight).range(-200..=200).suffix("%"))
                    .labelled_by(label.id);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Adjustments;
    use super::*;
    use crate::crop::command_position;
    use egui::{Event, Pos2, Rect};
    use image::{Rgba, RgbaImage};

    #[test]
    fn mixed_rows_share_the_original_channels_and_preserve_headroom_and_alpha() {
        let extended = [-4.7, 100.9, 279.7];
        assert_eq!(Mixer::default().apply(extended), extended);
        let mix = Mixer {
            rgb: [[0, 0, 100], [-100, 200, 0], [100, 0, 0]],
            monochrome: None,
        };
        assert_eq!(mix.apply([180., 20., 10.]), [10., -140., 180.]);
        let values = Adjustments {
            mixer: mix,
            ..Default::default()
        };
        let mut source = RgbaImage::from_pixel(2, 1, Rgba([180, 20, 10, 127]));
        source[(1, 0)][3] = 0;
        let result = values.render(&source);
        assert_eq!(result[(0, 0)], Rgba([10, 0, 180, 127]));
        assert_eq!(result[(1, 0)], source[(1, 0)]);
        assert_eq!(
            values.at_strength(50).mixer.apply([180., 20., 10.]),
            [95., -60., 95.]
        );
    }

    #[test]
    fn monochrome_interpolates_from_color_without_brightness_drift() {
        let mix = Mixer {
            monochrome: Some(MONO),
            ..Default::default()
        };
        let photo = [100., 0., 0.];
        assert_eq!(mix.at_strength(0), Mixer::default());
        assert_eq!(mix.at_strength(100), mix);
        assert_eq!(mix.apply(photo), [21.; 3]);
        for strength in 0..=100 {
            let part = mix.at_strength(strength);
            assert!(part.valid());
            assert_eq!(part.apply([127.; 3]), [127.; 3]);
            let expected = 21. * strength as f32 / 100.;
            let [r, g, b] = part.apply(photo);
            assert!((r - (100. - strength as f32 + expected)).abs() <= 0.51);
            assert!((g - expected).abs() <= 0.51 && g == b);
        }
    }

    #[test]
    fn saved_mixes_round_trip_and_reject_bad_weights_even_in_inactive_rows() {
        let original = Adjustments::default();
        assert!(
            serde_json::to_value(original)
                .unwrap()
                .get("mixer")
                .is_none()
        );
        let mixer: Mixer = serde_json::from_str(r#"{"monochrome":[-100,200,0]}"#).unwrap();
        assert_eq!(mixer.rgb, RGB);
        let values = Adjustments { mixer, ..original };
        let encoded = serde_json::to_vec(&values).unwrap();
        assert_eq!(
            serde_json::from_slice::<Adjustments>(&encoded).unwrap(),
            values
        );
        for json in [
            r#"{"monochrome":[-201,0,0]}"#,
            r#"{"rgb":[[201,0,0],[0,100,0],[0,0,100]],"monochrome":[21,72,7]}"#,
            r#"{"rgb":[[100,0,0],[0,100,0]]}"#,
        ] {
            assert!(serde_json::from_str::<Mixer>(json).is_err());
        }
    }

    #[test]
    fn compact_mixer_starts_collapsed_edits_one_output_toggles_mono_and_resets() {
        for mode in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            theme::apply(&ctx, crate::layout::Layout::FloatingControls);
            ctx.set_theme(mode);
            let mut editor = Editor::default();
            let mut frame = |mix: &mut Mixer, events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(278., 310.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                editor.show(ui, mix);
                                assert!(ui.min_rect().width() <= 279.);
                            });
                    },
                )
            };
            let mut mix = Mixer::default();
            let out = frame(&mut mix, vec![]);
            assert!(command_position(&out, tr("Monochrome")).is_none());
            let mut click = |mix: &mut Mixer, pos: Pos2| {
                frame(mix, vec![Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    frame(
                        mix,
                        vec![Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: egui::Modifiers::NONE,
                        }],
                    );
                }
                frame(mix, vec![])
            };
            let command = |out: &egui::FullOutput, name: &str| {
                command_position(out, tr(name)).unwrap_or_else(|| panic!("missing {name}"))
            };
            let out = click(&mut mix, command(&out, "Channel Mixer"));
            let out = click(&mut mix, command(&out, "Blue"));
            assert!(mix.is_identity());
            let rails: Vec<_> = out
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == egui::accesskit::Role::Slider)
                .filter_map(|(_, n)| n.bounds())
                .collect();
            assert_eq!(rails.len(), 3);
            let r = rails.iter().min_by(|a, b| a.y0.total_cmp(&b.y0)).unwrap();
            let out = click(
                &mut mix,
                egui::pos2(
                    (r.x0 + (r.x1 - r.x0) / 4.) as f32,
                    ((r.y0 + r.y1) / 2.) as f32,
                ),
            );
            assert!(mix.rgb[2][0] < 0);
            assert_eq!(mix.rgb[..2], RGB[..2]);
            let color_mix = mix;
            let out = click(&mut mix, command(&out, "Monochrome"));
            assert_eq!(mix.monochrome, Some(MONO));
            let out = click(&mut mix, command(&out, "Monochrome"));
            assert_eq!(mix, color_mix);
            click(&mut mix, command(&out, "Reset Channel Mixer"));
            assert_eq!(mix, Mixer::default());
        }
    }
}
