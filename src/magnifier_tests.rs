use super::*;
use crate::canvas::touch_events::{primary_touch, touch};
use crate::viewer::Viewer;
use egui::{Event, Modifiers, PointerButton, TouchPhase, pos2};

#[test]
fn oriented_workspace_surface_maps_zoom_and_pan_to_bounded_source_pixels() {
    let image = Rect::from_min_size(egui::pos2(-85., -150.), vec2(600., 880.));
    let surface = Surface::Workspace(image);
    let size = (300, 440);
    assert_eq!(surface.pixel_at(image.left_top(), size), Some((0, 0)));
    assert_eq!(
        surface.pixel_at(image.right_bottom(), size),
        Some((299, 439))
    );
    assert_eq!(surface.pixel_at(egui::pos2(15., 20.), size), Some((50, 85)));
    assert_eq!(surface.pixel_at(egui::pos2(520., 15.), size), None);
    assert_eq!(surface.pixel_at(image.center(), (0, 440)), None);
}

struct Photo {
    ctx: egui::Context,
    viewer: Viewer,
    time: f64,
}

fn pointer(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn key(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

impl Photo {
    fn new() -> Self {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        viewer.show_paste(
            &ctx,
            Arc::new(Decoded {
                pixels: image::RgbaImage::from_pixel(800, 600, image::Rgba([98, 132, 207, 255])),
                format: "PNG".into(),
            }),
        );
        let mut state = Self {
            ctx,
            viewer,
            time: 1.,
        };
        state.frame(vec![]);
        state
    }
    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.time += 0.016;
        // Leave the same 900-point canvas when the adjustment dock opens.
        let width = if self.viewer.region_editor_open() {
            1220.
        } else {
            900.
        };
        let raw = egui::RawInput {
            time: Some(self.time),
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 650.))),
            ..Default::default()
        };
        self.ctx.run(raw, |ctx| {
            self.viewer.shortcuts(ctx);
            if self.viewer.region_editor_open() {
                self.viewer.show_crop(ctx);
            } else {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| self.viewer.image_stage(ui, false));
            }
        })
    }
    fn activate(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos), key(Key::M, true)]);
        self.frame(vec![key(Key::M, false)]);
        assert_eq!(self.lens().center, Some(pos));
        assert!(self.lens().active());
    }
    fn lens(&self) -> &Magnifier {
        self.viewer
            .color_session()
            .map_or(&self.viewer.tools.magnifier, |s| &s.magnifier)
    }
    fn click(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![pointer(p, true)]);
        self.frame(vec![pointer(p, false)]);
    }
    fn drag(&mut self, start: Pos2, end: Pos2) {
        self.frame(vec![Event::PointerMoved(start), pointer(start, true)]);
        self.frame(vec![Event::PointerMoved(end)]);
        self.frame(vec![pointer(end, false)]);
    }
}

fn wheel(y: f32) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0., y),
        modifiers: Modifiers::NONE,
    }
}
fn percent(out: &egui::FullOutput, text: &str) -> bool {
    out.shapes
        .iter()
        .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==text))
}

#[test]
fn wheel_pinch_resize_move_and_double_click_leave_the_photo_and_view_unchanged() {
    let mut p = Photo::new();
    p.viewer.canvas.set_zoom(1.68);
    p.viewer.canvas.angle = 27.;
    let at = pos2(360., 250.);
    p.activate(at);
    let small = p.frame(vec![wheel(80.)]);
    let zoom = p.lens().options.percent;
    assert!((101..200).contains(&zoom) && percent(&small, &format!("{zoom}%")));
    p.frame(vec![Event::Zoom(2.)]);
    assert_eq!(
        p.lens().options.percent,
        (100. * (0.32_f32).exp() * 2.).round() as u16
    );
    let max = p.frame(vec![Event::Zoom(10.)]);
    assert!(percent(&max, "800%"));
    let hidden = {
        p.time += 2.;
        p.frame(vec![])
    };
    assert!(!percent(&hidden, "800%"));
    p.frame(vec![Event::PointerMoved(pos2(640., 310.)), wheel(-260.)]);
    assert_eq!(p.lens().options.percent, 800);
    p.drag(at + vec2(106., 106.), at + vec2(141., 141.));
    assert_eq!(p.lens().options.size, 282);
    assert_eq!(p.lens().center, Some(at));
    let shift = vec2(24., -30.);
    p.drag(at + vec2(7., 3.), at + vec2(7., 3.) + shift);
    assert_eq!(p.lens().center, Some(at + shift));
    p.click(at + shift);
    p.click(at + shift);
    assert_eq!(p.lens().options.percent, 100);
    p.frame(vec![wheel(-600.)]);
    assert_eq!(p.lens().options.percent, 100);
    assert_eq!(p.viewer.canvas.zoom, Some(1.68));
    assert_eq!(p.viewer.canvas.angle, 27.);
    assert!(!p.viewer.has_pixel_edits());
}

#[test]
fn floating_controls_work_in_both_modes_and_release_the_tile_on_close() {
    for editing in [false, true] {
        let mut p = Photo::new();
        p.ctx.set_visuals(if editing {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        if editing {
            p.viewer.start_light_color(&p.ctx);
            p.frame(vec![]);
            p.frame(vec![]);
        }
        let at = pos2(252., 306.);
        p.activate(at);
        let plus = at + vec2(42., 83.);
        for expected in [200, 400, 800, 800] {
            p.click(plus);
            assert_eq!(p.lens().options.percent, expected);
        }
        p.click(at + vec2(-72., -83.));
        assert!(p.lens().options.grid);
        p.click(at + vec2(-42., 83.));
        assert_eq!(p.lens().options.percent, 400);
        p.click(at + vec2(72., -83.));
        assert!(!p.lens().active() && p.lens().tile.is_none());
        assert_eq!(p.lens().options.percent, 400);
        assert_eq!(p.viewer.tools.magnifier.options.percent, 400);
        p.activate(at);
        assert!(percent(&p.frame(vec![]), "400%"));
        p.click(at + vec2(0., 83.));
        assert_eq!(p.lens().options.percent, 100);
        p.frame(vec![key(Key::Escape, true), key(Key::Escape, false)]);
        assert!(!p.lens().active());
        assert_eq!(p.viewer.color_session().is_some(), editing);
        assert!(p.viewer.canvas.zoom.is_none());
        assert!(!p.viewer.has_pixel_edits());
    }
}

#[test]
fn hold_over_a_pinned_lens_restores_position_and_light_color_inherits_settings() {
    let mut p = Photo::new();
    let start = pos2(250., 300.);
    p.activate(start);
    p.frame(vec![Event::Zoom(4.)]);
    p.frame(vec![key(Key::M, true)]);
    p.time += 0.5;
    p.frame(vec![Event::PointerMoved(pos2(550., 400.))]);
    assert!(p.lens().temporary());
    p.frame(vec![key(Key::M, false)]);
    assert!(!p.lens().temporary() && p.lens().active());
    assert_eq!(p.lens().center, Some(start));
    p.viewer.start_light_color(&p.ctx);
    p.frame(vec![]);
    assert!(!p.viewer.tools.magnifier.active());
    p.activate(start);
    assert_eq!(p.lens().options.percent, 400);
    p.frame(vec![Event::Zoom(2.)]);
    assert_eq!(p.viewer.tools.magnifier.options.percent, 800);
    p.frame(vec![Event::PointerMoved(pos2(720., 290.)), wheel(-200.)]);
    assert_eq!(p.lens().center, Some(start));
    assert_eq!(p.viewer.tools.magnifier.options.percent, 800);
    p.frame(vec![key(Key::M, true), key(Key::M, false)]);
    assert!(!p.lens().active());
}

#[test]
fn touchscreen_pinch_does_not_pan_the_photo_or_drop_the_lens() {
    let mut p = Photo::new();
    let at = pos2(330., 230.);
    p.activate(at);
    let fingers = |phase, dist| {
        let mut events = primary_touch(phase, at - vec2(dist, 0.));
        events.push(touch(2, phase, at + vec2(dist, 0.)));
        events
    };
    p.frame(fingers(TouchPhase::Start, 30.));
    p.frame(fingers(TouchPhase::Move, 60.));
    assert_eq!(p.lens().options.percent, 200);
    p.frame(vec![touch(2, TouchPhase::End, at + vec2(60., 0.))]);
    p.frame(primary_touch(TouchPhase::Move, at - vec2(90., 0.)));
    p.frame(primary_touch(TouchPhase::End, at - vec2(90., 0.)));
    assert_eq!(p.lens().center, Some(at));
    assert!(p.viewer.canvas.zoom.is_none());
    p.viewer.clear_image_edits();
    assert!(!p.lens().active() && p.lens().tile.is_none());
    assert_eq!(p.lens().options.percent, 200);
}

#[test]
fn escape_during_hold_cannot_reveal_a_second_lens_and_tapping_over_sliders_keeps_the_lens_visible()
{
    let mut p = Photo::new();
    let tex = p.viewer.picture.as_ref().unwrap().1.id();
    p.frame(vec![
        Event::PointerMoved(pos2(344., 275.)),
        key(Key::M, true),
    ]);
    p.time += 0.5;
    let output = p.frame(vec![key(Key::Escape, true), key(Key::Escape, false)]);
    assert!(!p.lens().active());
    assert_eq!(
        output
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape,egui::Shape::Mesh(m) if m.texture_id==tex))
            .count(),
        1
    );
    p.frame(vec![key(Key::M, false)]);
    assert!(!p.lens().active());
    p.viewer.start_light_color(&p.ctx);
    p.frame(vec![]);
    let out = p.frame(vec![]);
    let slider = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Brightness" => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .unwrap();
    p.frame(vec![Event::PointerMoved(slider), key(Key::M, true)]);
    p.frame(vec![key(Key::M, false)]);
    let lens = p.lens();
    assert!(lens.active());
    let glass = lens.geometry(p.ctx.content_rect(), lens.center.unwrap());
    assert!(!glass.contains(slider));
    assert!(p.ctx.content_rect().contains_rect(glass));
}
