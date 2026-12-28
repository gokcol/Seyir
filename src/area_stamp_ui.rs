//! Clone Stamp feedback is transient. Only sampling and painting change an area.
use super::*;
use crate::viewer::region_effect::StampPreview;
use egui::PointerButton::Primary;

#[derive(Clone, Copy)]
pub(super) enum Pointer {
    Sample(Pos2),
    Preview { at: Pos2, local: Pos2 },
    Painting(Pos2),
}

pub(super) struct Preview {
    areas: Vec<Area>,
    active: usize,
    input: StampPreview,
    layer_base: Option<image::RgbaImage>,
    last: Option<(Pos2, Vec2, bool)>,
    tile: Option<(egui::TextureHandle, Rect)>,
}

impl CropSelection {
    pub(super) fn stamp_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        image: Rect,
        size: [u32; 2],
    ) -> Option<Pointer> {
        let area = &mut self.areas[self.active];
        let rect = area.fitted(size);
        let local = |a: &Area, p| {
            ((a.map_point(size, p, true) - rect.min) / rect.size())
                .to_pos2()
                .clamp(Pos2::ZERO, pos2(1., 1.))
        };
        let (origin, alt, down, focused) = ui.input(|i| {
            (
                i.pointer.press_origin(),
                i.modifiers.alt,
                i.pointer.primary_down(),
                i.focused,
            )
        });
        if !focused {
            self.stamp_drag = false;
            return None;
        }
        let start = response.drag_started_by(Primary);
        let sample = area.effect.stamp_source().is_none() || alt;
        if let Some(pos) = response.interact_pointer_pos() {
            if response.clicked() || start {
                let point = to_image(image, origin.unwrap_or(pos));
                self.stamp_drag = false;
                if sample {
                    area.effect.sample_stamp(point);
                } else if area.contains(size, point) {
                    area.effect.stamp_at(local(area, point), true);
                    self.stamp_drag = start;
                }
            }
            if self.stamp_drag
                && (response.dragged_by(Primary) || response.drag_stopped_by(Primary))
            {
                area.effect
                    .stamp_at(local(area, to_image(image, pos)), false);
            }
        }
        self.stamp_drag &= down;
        if self.stamp_drag {
            // Keep the system pointer visible when dragging beyond the photo.
            return response
                .interact_pointer_pos()
                .filter(|p| image.contains(*p))
                .map(Pointer::Painting);
        }
        let hover = response.hover_pos();
        // The next stroke restarts at the chosen source. Don't cover the
        // stroke that just finished with that new sample until the mouse moves.
        if response.clicked() || response.drag_stopped() {
            self.stamp_release = hover;
        } else if self.stamp_release != hover {
            self.stamp_release = None;
        }
        let at = hover?;
        let point = to_image(image, at);
        if sample {
            Some(Pointer::Sample(at))
        } else if !area.contains(size, point) {
            ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
            None
        } else if self.stamp_release == Some(at) || response.dragged() {
            Some(Pointer::Painting(at))
        } else {
            Some(Pointer::Preview {
                at,
                local: local(area, point),
            })
        }
    }

    pub(super) fn paint_stamp_cursor(
        &self,
        ui: &egui::Ui,
        image: Rect,
        size: [u32; 2],
        rect: Rect,
        pointer: Option<Pointer>,
    ) {
        let area = &self.areas[self.active];
        let painter = ui.painter().with_clip_rect(image);
        area.draw_outline(&painter, rect, Stroke::new(1.25_f32, Color32::WHITE));
        let target = |at: Pos2, radius: f32| {
            for stroke in [
                Stroke::new(3.5_f32, Color32::BLACK),
                Stroke::new(1.5_f32, Color32::WHITE),
            ] {
                painter.circle_stroke(at, radius, stroke);
                for axis in [Vec2::X, Vec2::Y] {
                    for sign in [-1., 1.] {
                        let d = axis * sign;
                        painter.line_segment([at + d * 3., at + d * (radius + 5.)], stroke);
                    }
                }
            }
        };
        if pointer.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
        if let Some(Pointer::Sample(at)) = pointer {
            target(at, 10.);
            painter.circle_filled(at, 1.5, ui.visuals().selection.stroke.color);
            return;
        }
        if let Some(CropAction::Apply {
            x,
            y,
            width,
            height,
        }) = pixel_bounds(area.fitted(size), size)
            && let Some(sample) =
                area.effect
                    .stamp_marker([x, y, width, height], size, self.stamp_drag)
        {
            target(image.min + sample.to_vec2() * image.size(), 6.);
        }
        if let Some(Pointer::Painting(at) | Pointer::Preview { at, .. }) = pointer {
            let radius = (area.effect.stamp_radius() * image.size().min_elem()).max(1.);
            painter.circle_stroke(at, radius, (3., Color32::from_black_alpha(155)));
            painter.circle_stroke(at, radius, (1.25, Color32::WHITE));
        }
    }

    pub(super) fn paint_stamp_preview(&mut self, ui: &egui::Ui, image: Rect, local: Pos2) {
        let area = &self.areas[self.active];
        let base = area.effect.sample_image();
        let size = [base.width(), base.height()];
        let current = self
            .stamp_preview
            .as_ref()
            .is_some_and(|p| p.active == self.active && Area::same_visible(&p.areas, &self.areas));
        if !current {
            let Some(CropAction::Apply {
                x,
                y,
                width,
                height,
            }) = pixel_bounds(area.fitted(size), size)
            else {
                return;
            };
            let mut input = base.clone();
            let (prior, start) = Self::input_before(&self.areas, self.active);
            Self::render_into(&prior[..start], &mut input, true);
            let layer_base = area.layer.needs_mix().then(|| input.clone());
            Self::render_into(&prior[start..], &mut input, true);
            self.stamp_preview = Some(Preview {
                layer_base,
                input: StampPreview::new(&area.effect, input, [x, y, width, height]),
                areas: self.areas.clone(),
                active: self.active,
                last: None,
                tile: None,
            });
        }
        let cache = self.stamp_preview.as_mut().unwrap();
        let dark = ui.visuals().dark_mode;
        let key = (local, image.size(), dark);
        if cache.last != Some(key) {
            cache.last = Some(key);
            let later = &self.areas[self.active + 1..];
            let pixels = cache.input.dab(
                &area.effect,
                local,
                cache.layer_base.is_some() || later.iter().any(|a| a.shown() && a.effect.active()),
                |image| {
                    if let Some(base) = &cache.layer_base {
                        let count = later
                            .iter()
                            .take_while(|a| a.layer.id == area.layer.id)
                            .count();
                        let mut siblings = later[..count].to_vec();
                        for a in &mut siblings {
                            std::sync::Arc::make_mut(&mut a.layer).unblended();
                        }
                        Self::render_into(&siblings, image, true);
                        layers::mix(base, image, area.layer.opacity, area.layer.blend, None);
                        Self::render_into(&later[count..], image, true);
                    } else {
                        Self::render_into(later, image, true)
                    }
                },
            );
            // Upload only the brush footprint. Transparent padding prevents
            // filtering the outermost texels across the edge of the brush.
            if pixels.is_empty() {
                cache.tile = None;
                return;
            }
            let mut region = Rect::NOTHING;
            for &(x, y, _) in &pixels {
                region.extend_with(pos2(x as f32, y as f32));
            }
            let dims = vec2(size[0] as f32, size[1] as f32);
            let min = region.min.to_vec2() - Vec2::splat(1.);
            let max = region.max.to_vec2() + Vec2::splat(2.);
            let mut tile = egui::ColorImage::filled(
                [(max.x - min.x) as usize, (max.y - min.y) as usize],
                Color32::TRANSPARENT,
            );
            let canvas = theme::canvas(ui.ctx());
            let mark = if dark {
                Color32::from_white_alpha(36)
            } else {
                Color32::from_black_alpha(36)
            };
            for (x, y, image::Rgba([r, g, b, a])) in pixels {
                let p = vec2(x as f32, y as f32);
                let mut color = Color32::from_rgba_unmultiplied(r, g, b, a);
                if a < 255 {
                    // Match the editor's checkerboard instead of showing
                    // unmodified pixels underneath a transparent sample.
                    let t = (p + Vec2::splat(0.5)) * image.size() / dims / 8.;
                    let bg = if (t.x as u32 + t.y as u32).is_multiple_of(2) {
                        canvas.blend(mark)
                    } else {
                        canvas
                    };
                    color = bg.blend(color);
                }
                tile[((p.x - min.x) as usize, (p.y - min.y) as usize)] = color;
            }
            let rect = Rect::from_min_max((min / dims).to_pos2(), (max / dims).to_pos2());
            if let Some((texture, bounds)) = &mut cache.tile {
                texture.set(tile, egui::TextureOptions::LINEAR);
                *bounds = rect;
            } else {
                cache.tile = Some((
                    ui.ctx().load_texture(
                        "Clone Stamp preview",
                        tile,
                        egui::TextureOptions::LINEAR,
                    ),
                    rect,
                ));
            }
        }
        if let Some((texture, bounds)) = &cache.tile {
            ui.painter().with_clip_rect(image).image(
                texture.id(),
                from_image(image, *bounds),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        }
    }
}
