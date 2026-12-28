use super::super::remember;
use super::*;
use egui::{Key, Modifiers};
use serde::{Deserialize, Serialize};
const LIBRARY: &str = "collage-library.json";
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Palette(
    Theme,
    [u8; 3],
    u32,
    u32,
    u32,
    #[serde(default)] background::Background,
);
#[derive(Serialize, Deserialize, Default)]
pub(super) struct Library {
    #[serde(default)]
    pub(super) designs: Vec<presets::SavedDesign>,
    favorites: Vec<Template>,
    palettes: Vec<Palette>,
}
#[derive(Default)]
pub(super) struct Extras {
    pub(super) library: Library,
    pub(super) design_name: String,
    pub(super) dimensions: Option<[String; 2]>,
    pub(super) style: Option<text::Lettering>,
    pub(super) nudge: Option<Vec2>,
}
impl Extras {
    pub(super) fn load() -> Self {
        let mut library: Library = remember::load(LIBRARY).unwrap_or_default();
        library
            .palettes
            .retain(|p| p.2 <= 42 && p.3 <= 80 && p.4 <= 50 && p.5.valid());
        library.palettes.truncate(12);
        library.designs.retain(presets::SavedDesign::valid);
        Self {
            library,
            ..Default::default()
        }
    }
}
impl Editor {
    pub(super) fn save_library(&mut self) {
        if let Err(e) = remember::save(LIBRARY, &self.extras.library) {
            self.message = Some(Err(e.to_string()));
        }
    }
    pub(super) fn ordered_templates(&self) -> [Template; 24] {
        let mut all = Template::ALL;
        all.sort_by_key(|t| !self.extras.library.favorites.contains(t));
        all
    }
    pub(super) fn template_star(&mut self, ui: &Ui, card: Rect, t: Template, hover: bool) -> bool {
        let list = &mut self.extras.library.favorites;
        let saved = list.contains(&t);
        let r = Rect::from_min_size(card.min + vec2(2., 2.), Vec2::splat(20.));
        if !(hover || saved || self.gallery || ui.rect_contains_pointer(r)) {
            return false;
        }
        let control = ui
            .interact(r, ui.id().with(("star", t)), Sense::click())
            .on_hover_text(tr("Favourites"));
        ui.painter().rect_filled(r, 7, ui.visuals().window_fill);
        panel_ui::glyph(
            ui,
            r.shrink(2.),
            Glyph::Star(saved),
            if saved {
                Color32::from_rgb(228, 152, 31)
            } else {
                ui.visuals().text_color()
            },
        );
        if !control.clicked() {
            return false;
        }
        if saved {
            list.retain(|v| *v != t);
        } else {
            list.push(t);
        }
        self.strip_view = None;
        self.save_library();
        true
    }
    pub(super) fn palette_button(&mut self, ui: &mut Ui) {
        ui.menu_button("★", |ui| {
            let p = &mut self.plan;
            let palette = Palette(
                p.theme,
                p.background,
                p.spacing,
                p.margin,
                p.corners,
                p.backdrop,
            );
            let list = &mut self.extras.library.palettes;
            let mut change = false;
            if ui
                .add_enabled(
                    !list.contains(&palette) && list.len() < 12,
                    ActionButton::new(Glyph::Save, tr("Save theme")),
                )
                .clicked()
            {
                list.push(palette);
                change = true;
            }
            let mut remove = None;
            for (i, &item) in list.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(32., 22.), Sense::hover());
                    let [a, b, c] = item.1;
                    ui.painter().rect_filled(r, 5, Color32::from_rgb(a, b, c));
                    if ui
                        .selectable_label(
                            item == palette,
                            format!("{} · {}", tr(item.0.label()), i + 1),
                        )
                        .clicked()
                    {
                        Palette(
                            p.theme,
                            p.background,
                            p.spacing,
                            p.margin,
                            p.corners,
                            p.backdrop,
                        ) = item;
                        ui.close();
                    }
                    if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                list.remove(i);
                change = true;
            }
            if change {
                self.save_library();
            }
        })
        .response
        .on_hover_text(tr("Save theme"));
    }
    pub(super) fn output_presets(&mut self, ui: &mut Ui) {
        for (name, ratio, edge) in [
            ("Instagram", (1, 1), 1080),
            ("Instagram · 4:5", (4, 5), 1350),
            ("Stories", (9, 16), 1920),
            ("Wallpaper", (16, 9), 1920),
            ("Print", (3, 2), 1800),
        ] {
            let scale = edge / ratio.0.max(ratio.1);
            if ui
                .button(format!(
                    "{}   {} × {}",
                    tr(name),
                    ratio.0 * scale,
                    ratio.1 * scale
                ))
                .clicked()
            {
                self.plan.canvas = None;
                self.plan.ratio = ratio;
                self.plan.long_edge = edge;
                self.jpeg = true;
                ui.close();
            }
        }
    }
    pub(super) fn queue_nudge(&mut self, ctx: &egui::Context) -> bool {
        self.extras.nudge = None;
        if !self.text_open
            || self.gallery
            || self.reframing
            || self.multiple()
            || self.text_drag.is_some()
            || !self
                .plan
                .photos
                .get(self.selected)
                .is_some_and(|p| p.text.visible())
        {
            return false;
        }
        self.extras.nudge = ctx.input_mut(|i| {
            let m = i.modifiers;
            if !(m.is_none() || m == Modifiers::SHIFT) {
                return None;
            }
            for (k, d) in [
                (Key::ArrowLeft, -Vec2::X),
                (Key::ArrowRight, Vec2::X),
                (Key::ArrowUp, -Vec2::Y),
                (Key::ArrowDown, Vec2::Y),
            ] {
                if i.consume_key(m, k) {
                    return Some(d * if m.shift { 10. } else { 1. });
                }
            }
            None
        });
        self.extras.nudge.is_some()
    }
}
