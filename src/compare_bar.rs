//! Compare commands stay centered independently of the two file names.
use super::panel_ui::{ActionButton, Glyph, clipped_text, glyph};
use crate::i18n::tr;
use eframe::egui::{self, Align2, FontId, Rect, Sense, Ui, Vec2, pos2, vec2};

#[derive(Default)]
pub(super) struct Response {
    pub swap: bool,
    pub overlay: bool,
    pub keep: bool,
    pub end: bool,
}

pub(super) fn show(
    ui: &mut Ui,
    reference: &str,
    current: &str,
    swapped: bool,
    held: bool,
    can_keep: bool,
) -> Response {
    let mut buttons = [
        ActionButton::new(Glyph::Swap, "Swap sides"),
        ActionButton::new(Glyph::Eye, "Hold to compare")
            .key("B")
            .active(held),
        ActionButton::new(Glyph::Winner, "Keep winner").active(true),
        ActionButton::new(Glyph::Close, "End Compare").key("Esc"),
    ];
    let width = ui.available_width();
    let gap = 6.;
    let mut controls = buttons.iter().map(|b| b.width(ui)).sum::<f32>() + 3. * gap;
    // Keep all labels when the commands can fit on their own line.
    if controls + 16. > width {
        buttons = buttons.map(|b| b.compact(true));
        controls = buttons[0].width(ui) * 4. + 3. * gap;
    }
    let stacked = width < controls + 328.;
    let height = if stacked { 72. } else { 46. };
    let (bar, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let visuals = ui.visuals();
    ui.painter().rect_filled(bar, 0, visuals.panel_fill);
    ui.painter()
        .hline(bar.x_range(), bar.bottom() - 0.5, visuals.window_stroke);

    let center = pos2(bar.center().x, bar.top() + 23.);
    let group = Rect::from_center_size(center, vec2(controls.min(width), 30.));
    let mut commands = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(group)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    commands.spacing_mut().item_spacing.x = gap;
    let [swap, peek, keep, end] = buttons;
    let swap = commands.add(swap).clicked();
    let overlay = commands.add(peek).is_pointer_button_down_on() || held;
    let keep = commands.add_enabled(can_keep, keep).clicked();
    let end = commands.add(end).clicked();

    let y = if stacked { bar.top() + 54. } else { center.y };
    let space = ((width - if stacked { 0. } else { controls }) * 0.5 - 20.).max(0.);
    let other = if overlay { reference } else { current };
    for right in [false, true] {
        let pinned = right == (swapped ^ swap);
        let x = if right {
            bar.right() - 10. - space
        } else {
            bar.left() + 10.
        };
        let slot = Rect::from_min_size(pos2(x, y - 13.), vec2(space, 26.));
        caption(
            ui,
            slot,
            if pinned { reference } else { other },
            pinned,
            right,
        );
    }
    Response {
        swap,
        overlay,
        keep,
        end,
    }
}

fn caption(ui: &Ui, slot: Rect, name: &str, pinned: bool, right: bool) {
    if slot.width() < 24. {
        return;
    }
    let v = ui.visuals();
    let ink = v.selection.stroke.color;
    let label = tr("Pinned");
    let measure = |s: &str, size| {
        ui.painter()
            .layout_no_wrap(s.into(), FontId::proportional(size), ink)
            .size()
            .x
    };
    let badge_width = measure(label, 11.5) + 33.;
    let full = pinned && badge_width + 65. <= slot.width();
    let badge = if full { badge_width } else { 22. };
    let width = (badge + 7. + measure(name, 13.).ceil()).min(slot.width());
    let x = if right {
        slot.right() - width
    } else {
        slot.left()
    };
    let tag = Rect::from_min_size(pos2(x, slot.center().y - 11.), vec2(badge, 22.));
    if pinned {
        ui.painter().rect_filled(tag, 7, v.selection.bg_fill);
        if full {
            ui.painter().text(
                tag.left_center() + vec2(24., 0.),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(11.5),
                ink,
            );
        }
    }
    let icon = if pinned { Glyph::Pin } else { Glyph::Image };
    glyph(
        ui,
        Rect::from_center_size(tag.left_center() + vec2(11., 0.), Vec2::splat(17.)),
        icon,
        ink,
    );
    let text = Rect::from_min_max(pos2(tag.right() + 7., slot.top()), slot.max);
    if text.width() > 0. {
        clipped_text(ui, text, name, 13., v.text_color());
    }
    let tip = if pinned {
        format!("{label} · {name}")
    } else {
        name.into()
    };
    let rect = Rect::from_min_max(pos2(x, slot.top()), pos2(x + width, slot.bottom()));
    let response = ui.interact(rect, ui.id().with(("compare-name", right)), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &tip));
    response.on_hover_text(tip);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{i18n::Language, layout::Layout, theme};
    use egui::{Context, Event, FullOutput, Pos2};

    fn frame(
        ctx: &Context,
        width: f32,
        events: Vec<Event>,
        swapped: bool,
        held: bool,
        enabled: bool,
    ) -> (FullOutput, Response) {
        let mut state = Response::default();
        let output = ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 120.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        state = show(ui, "Cove.svg", "Dusk.svg", swapped, held, enabled);
                        assert!(ui.min_rect().width() <= width + 1.);
                        assert!(ui.cursor().top() <= 72. + ui.spacing().item_spacing.y + 1.);
                    });
            },
        );
        (output, state)
    }

    fn label(out: &FullOutput, name: &str) -> Option<Pos2> {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == name => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        })
    }

    #[test]
    fn compare_follows_the_pinned_side_and_only_peeks_while_held() {
        let ctx = Context::default();
        Language::English.activate();
        let render =
            |events, swapped, held, can_keep| frame(&ctx, 1100., events, swapped, held, can_keep);
        let (out, _) = render(vec![], false, false, false);
        let press = |name, pressed| {
            let pos = label(&out, name).unwrap();
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        assert!(label(&out, "Pinned").unwrap().x < 550.);
        for enabled in [false, true] {
            render(vec![], false, false, enabled);
            render(press("Keep winner", true), false, false, enabled);
            assert_eq!(
                render(press("Keep winner", false), false, false, enabled)
                    .1
                    .keep,
                enabled
            );
        }
        render(press("Swap sides", true), false, false, true);
        let (swapped, action) = render(press("Swap sides", false), false, false, true);
        assert!(action.swap);
        assert!(label(&swapped, "Pinned").unwrap().x > 550.);
        assert!(label(&swapped, "Dusk.svg").unwrap().x < 550.);
        let (peek, action) = render(press("Hold to compare", true), true, false, true);
        assert!(action.overlay && label(&peek, "Dusk.svg").is_none());
        let (normal, action) = render(press("Hold to compare", false), true, false, true);
        assert!(!action.overlay && label(&normal, "Dusk.svg").is_some());
        assert!(render(vec![], true, true, true).1.overlay);
        render(press("End Compare", true), true, false, true);
        assert!(render(press("End Compare", false), true, false, true).1.end);
    }

    #[test]
    fn compare_labels_fit_both_themes_and_all_languages() {
        let ctx = Context::default();
        for &lang in Language::ALL {
            lang.activate();
            theme::install_ui_font(&ctx, false);
            for style in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
                theme::set_appearance(&ctx, style);
                theme::apply(&ctx, Layout::StudioDesk);
                for width in [218., 680., 1280.] {
                    let (out, _) = frame(&ctx, width, vec![], false, false, true);
                    let mut buttons = vec![];
                    for shape in &out.shapes {
                        if let egui::Shape::Rect(r) = &shape.shape
                            && (r.rect.height() - 30.).abs() < 0.1
                        {
                            assert!(r.rect.left() >= 0. && r.rect.right() <= width);
                            assert!(buttons.iter().all(|b: &Rect| !b.intersects(r.rect)));
                            buttons.push(r.rect);
                        }
                    }
                    assert_eq!(buttons.len(), 4, "{lang:?} {width}");
                    for name in ["Cove.svg", "Dusk.svg"] {
                        assert!(label(&out, name).is_some());
                    }
                    if width > 1000. {
                        for key in [
                            "Swap sides",
                            "Hold to compare",
                            "Keep winner",
                            "End Compare",
                            "Pinned",
                        ] {
                            assert!(label(&out, tr(key)).is_some(), "{lang:?} {key}");
                        }
                    }
                }
            }
        }
        Language::English.activate();
    }
}
