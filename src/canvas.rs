//! Pan, zoom and rotate the viewport without modifying the source pixels.
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use image::{Rgba, RgbaImage};

#[path = "view_preferences.rs"]
mod preferences;
#[path = "tiles.rs"]
mod tiles;
pub(crate) use preferences::Preferences;
#[derive(Default)]
pub struct Canvas {
    aids: preferences::Aids,
    axis: Option<usize>,
    detail: tiles::Tiles,
    pub(crate) smooth: bool,
    pub(crate) slide_motion: Option<f32>,
    last: Option<(Quad, Rect, egui::TextureId)>,
    focus: Option<Vec2>,
    restore: bool,
    shown: Option<(f32, Vec2)>,
    entrance: Option<(Rect, Option<f64>)>,
    pub zoom: Option<f32>,
    pub angle: f32,
    offset: Vec2,
    display_zoom: f32,
    touch: TouchGesture,
    last_tap: Option<(f64, Pos2)>,
}

impl Clone for Canvas {
    fn clone(&self) -> Self {
        Self {
            aids: self.aids.clone(),
            axis: self.axis,
            detail: Default::default(),
            smooth: self.smooth,
            slide_motion: self.slide_motion,
            last: None,
            focus: self.focus,
            restore: self.restore,
            shown: None,
            entrance: None,
            zoom: self.zoom,
            angle: self.angle,
            offset: self.offset,
            display_zoom: self.display_zoom,
            touch: TouchGesture::default(),
            last_tap: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Swipe {
    Previous,
    Next,
}

type ContactId = (egui::TouchDeviceId, egui::TouchId);
pub(crate) const HOLD_SECONDS: f64 = 0.55;
pub(crate) const TOUCH_SLOP: f32 = 12.;

#[derive(Clone, Copy, Default)]
enum TouchGesture {
    #[default]
    Idle,
    Single {
        contact: ContactId,
        start: Pos2,
        last: Pos2,
        started_at: f64,
        pan: bool,
        moved: bool,
    },
    Pinch,
    Menu,
    Suppressed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum TransitionStyle {
    #[default]
    Instant,
    Fade,
    Slide,
    Zoom,
    Wipe,
    Push,
}

impl TransitionStyle {
    pub(crate) const ALL: [Self; 6] = [
        Self::Instant,
        Self::Fade,
        Self::Slide,
        Self::Zoom,
        Self::Wipe,
        Self::Push,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Instant => "Instant",
            Self::Fade => "Fade",
            Self::Slide => "Slide",
            Self::Zoom => "Zoom",
            Self::Wipe => "Wipe",
            Self::Push => "Push",
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Instant => "instant",
            Self::Fade => "fade",
            Self::Slide => "slide",
            Self::Zoom => "zoom",
            Self::Wipe => "wipe",
            Self::Push => "push",
        }
    }
}

pub(crate) struct Transition<'a> {
    pub opaque: bool,
    pub style: TransitionStyle,
    pub previous: &'a Canvas,
    pub texture: egui::TextureId,
    pub size: [u32; 2],
    pub progress: f32,
    pub forward: bool,
}

#[derive(Clone, Copy)]
struct Layer {
    clip: Rect,
    offset: Vec2,
    scale: f32,
    opacity: f32,
}

impl Layer {
    fn new(view: Rect) -> Self {
        Self {
            clip: view,
            offset: Vec2::ZERO,
            scale: 1.,
            opacity: 1.,
        }
    }
}

impl Transition<'_> {
    fn layers(&self, view: Rect) -> (Layer, Layer) {
        let mut outgoing = Layer::new(view);
        let mut incoming = Layer::new(view);
        let time = self.progress.clamp(0., 1.);
        let progress = time * time * (3. - 2. * time);
        let direction = if self.forward { 1. } else { -1. };
        match self.style {
            TransitionStyle::Instant => outgoing.opacity = 0.,
            TransitionStyle::Fade | TransitionStyle::Zoom => {
                outgoing.opacity = 1. - progress;
                incoming.opacity = progress;
                if self.style == TransitionStyle::Zoom {
                    outgoing.scale = 1. + direction * 0.06 * progress;
                    incoming.scale = 1. - direction * 0.06 * (1. - progress);
                }
            }
            TransitionStyle::Slide | TransitionStyle::Wipe | TransitionStyle::Push => {
                if self.forward {
                    let edge = view.right() - view.width() * progress;
                    outgoing.clip.max.x = edge;
                    incoming.clip.min.x = edge;
                } else {
                    let edge = view.left() + view.width() * progress;
                    outgoing.clip.min.x = edge;
                    incoming.clip.max.x = edge;
                }
                if self.style != TransitionStyle::Wipe {
                    incoming.offset.x = direction * view.width() * (1. - progress);
                }
                if self.style == TransitionStyle::Push {
                    outgoing.offset.x = -direction * view.width() * progress;
                }
            }
        }
        (outgoing, incoming)
    }
}

/// Image and viewport dimensions in screen points, before zoom and transition effects.
struct ImageView {
    view: Rect,
    image: Vec2,
    rotated: Vec2,
    sin: f32,
    cos: f32,
}

impl ImageView {
    fn new(view: Rect, size: [u32; 2], pixels_per_point: f32, angle: f32) -> Self {
        let image = egui::vec2(size[0] as f32, size[1] as f32) / pixels_per_point;
        let (sin, cos) = f64::from(angle).to_radians().sin_cos();
        let (sin, cos) = (sin as f32, cos as f32);
        let rotated = egui::vec2(
            image.x * cos.abs() + image.y * sin.abs(),
            image.x * sin.abs() + image.y * cos.abs(),
        );
        Self {
            view,
            image,
            rotated,
            sin,
            cos,
        }
    }

    fn fit_zoom(&self) -> f32 {
        ((self.view.size() - Vec2::splat(24.)).max(Vec2::splat(1.)) / self.rotated)
            .min_elem()
            .min(1.)
    }

    fn pan_limit(&self, zoom: f32) -> Vec2 {
        (self.rotated * zoom - self.view.size()).max(Vec2::ZERO) * 0.5
    }

    fn quad(&self, canvas: &Canvas, layer: Layer) -> Quad {
        let mut zoom = canvas.zoom.unwrap_or_else(|| self.fit_zoom());
        let mut offset = canvas.offset;
        // Only change the rendered quad. Manual zoom and pan always take over.
        if canvas.zoom.is_none()
            && let Some(t) = canvas.slide_motion
        {
            zoom *= 1. + 0.10 * t;
            let drift = self.pan_limit(zoom) * (2. * t - 1.);
            offset = egui::vec2(drift.x, -drift.y) * 0.65;
        }
        let limit = self.pan_limit(zoom);
        Quad {
            center: self.view.center() + offset.clamp(-limit, limit) + layer.offset,
            half: self.image * (zoom * 0.5 * layer.scale),
            sin: self.sin,
            cos: self.cos,
        }
    }
}

#[derive(Clone, Copy)]
struct Quad {
    center: Pos2,
    half: Vec2,
    sin: f32,
    cos: f32,
}

impl Quad {
    fn covers(&self, other: &Self) -> bool {
        let h = other.half;
        [
            egui::vec2(-h.x, -h.y),
            egui::vec2(h.x, -h.y),
            h,
            egui::vec2(-h.x, h.y),
        ]
        .into_iter()
        .all(|p| {
            self.contains(
                other.center
                    + egui::vec2(
                        p.x * other.cos - p.y * other.sin,
                        p.x * other.sin + p.y * other.cos,
                    ),
            )
        })
    }

    fn contains(&self, pos: Pos2) -> bool {
        let delta = pos - self.center;
        let image_x = delta.x * self.cos + delta.y * self.sin;
        let image_y = -delta.x * self.sin + delta.y * self.cos;
        image_x.abs() <= self.half.x && image_y.abs() <= self.half.y
    }

    fn magnify(&self, ui: &egui::Ui, texture: egui::TextureId, view: Rect, pointer: Pos2) {
        let side = view.size().min_elem().min(184.);
        let lens = Rect::from_center_size(pointer, Vec2::splat(side)).intersect(view);
        let painter = ui.painter().with_clip_rect(lens);
        painter.rect_filled(lens, 0, crate::theme::canvas(ui.ctx()));
        // Scale the displayed quad about the pointer, retaining its rotation and pan.
        let detail = Quad {
            center: pointer + (self.center - pointer) * 3.,
            half: self.half * 3.,
            ..*self
        };
        detail.draw(ui, texture, Layer::new(lens));
        painter.rect_stroke(lens, 0, (3., Color32::BLACK), egui::StrokeKind::Inside);
        painter.rect_stroke(
            lens.shrink(1.),
            0,
            (1., Color32::WHITE),
            egui::StrokeKind::Inside,
        );
        painter.circle_stroke(pointer, 4., (2., Color32::BLACK));
        painter.circle_stroke(pointer, 4., (1., Color32::WHITE));
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    }

    fn draw(&self, ui: &egui::Ui, texture: egui::TextureId, layer: Layer) {
        self.draw_uv(
            ui,
            texture,
            layer,
            Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.)),
        );
    }
    fn draw_uv(&self, ui: &egui::Ui, texture: egui::TextureId, layer: Layer, source: Rect) {
        if layer.opacity <= 0. || layer.clip.width() <= 0. {
            return;
        }
        let tint = Color32::from_white_alpha((255. * layer.opacity).round() as u8);
        let half = self.half;
        let mut mesh = egui::Mesh::with_texture(texture);
        for (corner, uv) in [
            (egui::vec2(-half.x, -half.y), egui::pos2(0., 0.)),
            (egui::vec2(half.x, -half.y), egui::pos2(1., 0.)),
            (egui::vec2(half.x, half.y), egui::pos2(1., 1.)),
            (egui::vec2(-half.x, half.y), egui::pos2(0., 1.)),
        ] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: self.center
                    + egui::vec2(
                        corner.x * self.cos - corner.y * self.sin,
                        corner.x * self.sin + corner.y * self.cos,
                    ),
                uv: source.min + source.size() * uv.to_vec2(),
                color: tint,
            });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        let bounds = Rect::from_points(&[
            mesh.vertices[0].pos,
            mesh.vertices[1].pos,
            mesh.vertices[2].pos,
            mesh.vertices[3].pos,
        ]);
        if layer.clip.intersects(bounds) {
            ui.painter()
                .with_clip_rect(layer.clip)
                .add(egui::Shape::mesh(mesh));
        }
    }
}

impl Canvas {
    pub(crate) fn locked(&self, keep_position: bool) -> Self {
        Self {
            axis: self.axis,
            zoom: self.zoom,
            focus: self.focus.filter(|_| keep_position),
            restore: keep_position && self.zoom.is_some(),
            ..Default::default()
        }
    }
    pub(crate) fn linked_lens(&self, ui: &egui::Ui, other: &Self) {
        // The temporary 3× lens is specific to linked comparison. A still
        // image uses the adjustable source-pixel lens, even when M is held.
        if let (Some((src, from, source)), Some(p)) =
            (self.last, ui.input(|i| i.pointer.hover_pos()))
            && from.contains(p)
            && src.contains(p)
            && ui.rect_contains_pointer(from)
            && ui.input(|i| {
                i.focused && i.modifiers.is_none() && !i.any_touches() && i.key_down(egui::Key::M)
            })
        {
            src.magnify(ui, source, from, p);
            let Some((to, view, texture)) = other.last else {
                return;
            };
            let d = p - src.center;
            let uv =
                egui::vec2(d.x * src.cos + d.y * src.sin, d.y * src.cos - d.x * src.sin) / src.half;
            let off = uv * to.half;
            let mapped = to.center
                + egui::vec2(
                    off.x * to.cos - off.y * to.sin,
                    off.y * to.cos + off.x * to.sin,
                );
            if view.contains(mapped) {
                to.magnify(ui, texture, view, mapped);
            }
        }
    }
    pub(crate) fn sync_view(&mut self, source: &Self) {
        self.axis = source.axis;
        self.zoom = source.zoom;
        self.offset = source.offset;
    }

    pub(crate) fn enter_from(&mut self, rect: Rect) {
        self.entrance = Some((rect, None));
    }
    pub(crate) fn fit_axis(&mut self, width: bool) {
        self.fit();
        self.axis = Some(usize::from(!width));
    }

    // Inverse of the painted quad, including rotation, view scaling and pan.
    pub(crate) fn pixel_at(&self, p: Pos2, size: (u32, u32)) -> Option<(u32, u32)> {
        let (q, view, _) = self.last?;
        if !q.contains(p) || !view.contains(p) || size.0 == 0 || size.1 == 0 {
            return None;
        }
        let d = p - q.center;
        let uv = (egui::vec2(d.x * q.cos + d.y * q.sin, d.y * q.cos - d.x * q.sin) / q.half
            + Vec2::splat(1.))
            * 0.5;
        Some(((uv.x * size.0 as f32) as u32, (uv.y * size.1 as f32) as u32))
            .map(|(x, y)| (x.min(size.0 - 1), y.min(size.1 - 1)))
    }
    pub(crate) fn upright_frame(&self) -> Option<Rect> {
        let (q, _, _) = self.last?;
        (q.cos > 0.99999).then(|| Rect::from_center_size(q.center, q.half * 2.))
    }
    pub fn fit(&mut self) {
        self.axis = None;
        self.focus = None;
        self.restore = false;
        self.zoom = None;
        self.offset = Vec2::ZERO;
    }

    pub fn zoom_ratio(&self) -> f32 {
        self.zoom.unwrap_or(self.display_zoom.max(f32::EPSILON))
    }

    pub fn set_zoom(&mut self, value: f32) {
        if value.is_finite() {
            self.axis = None;
            self.zoom = Some(value.clamp(0.1, 10.0));
        }
    }

    pub fn step_zoom(&mut self, factor: f32) {
        self.set_zoom(self.zoom_ratio() * factor);
    }

    pub fn rotate_by(&mut self, angle: f32) {
        self.angle = normalize_angle(self.angle + angle);
    }

    pub(crate) fn paint_still(&self, ui: &mut egui::Ui, texture: egui::TextureId, size: [u32; 2]) {
        let (view, _) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.)),
            egui::Sense::hover(),
        );
        self.paint_region(ui, texture, size, view, view);
    }

    /// Compute geometry against the full canvas. Moving the divider changes
    /// the scissor rectangle without resizing or resampling either image.
    pub(crate) fn paint_region(
        &self,
        ui: &egui::Ui,
        texture: egui::TextureId,
        size: [u32; 2],
        view: Rect,
        clip: Rect,
    ) {
        let image = ImageView::new(view, size, ui.ctx().pixels_per_point(), self.angle);
        let layer = Layer::new(view.intersect(clip));
        image.quad(self, layer).draw(ui, texture, layer);
    }

    pub(crate) fn paint(
        &mut self,
        ui: &mut egui::Ui,
        texture: egui::TextureId,
        size: [u32; 2],
        transition: Option<Transition<'_>>,
        touch_allowed: bool,
        detail: Option<(&RgbaImage, usize)>,
    ) -> (egui::Response, Option<Pos2>, Option<Swipe>) {
        let (view, response) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.)),
            egui::Sense::click_and_drag(),
        );
        let ratio = ui.ctx().pixels_per_point();
        let image = ImageView::new(view, size, ratio, self.angle);
        self.display_zoom = image.fit_zoom();
        if let Some(axis) = self.axis {
            let ratio = (view.size()[axis] / image.rotated[axis]).min(10.);
            if self.zoom.is_none() && axis == 0 {
                self.offset.y = image.pan_limit(ratio).y;
            }
            self.zoom = Some(ratio);
        }
        self.last = None;
        if touch_allowed
            && ui.input(|i| i.focused && i.modifiers.is_none() && i.key_down(egui::Key::Q))
        {
            image
                .quad(&Self::default(), Layer::new(view))
                .draw(ui, texture, Layer::new(view));
            self.touch = TouchGesture::Suppressed;
            return (response, None, None);
        }
        if std::mem::take(&mut self.restore)
            && let Some(focus) = self.focus
        {
            self.offset = focus * image.rotated * self.zoom_ratio();
        }
        // Window, DPI, zoom and rotation can change between input events.
        let limit = image.pan_limit(self.zoom_ratio());
        self.offset = self.offset.clamp(-limit, limit);
        let native_touch = ui.input(|input| {
            input.any_touches()
                || input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Touch { .. }))
        });
        let swipe = if native_touch {
            // winit also supplies mouse events for the first finger.
            self.touch_input(ui, &response, &image, touch_allowed, limit != Vec2::ZERO)
        } else {
            self.touch = TouchGesture::Idle;
            if touch_allowed {
                self.pointer_input(ui, &response, view);
                if response.double_clicked_by(egui::PointerButton::Primary)
                    && let Some(p) = response.interact_pointer_pos()
                    && image.quad(self, Layer::new(view)).contains(p)
                {
                    self.toggle_zoom(&image, p, false);
                }
            }
            None
        };
        let limit = image.pan_limit(self.zoom_ratio());
        self.offset = self.offset.clamp(-limit, limit);
        if !native_touch && limit != Vec2::ZERO {
            if response.dragged_by(egui::PointerButton::Primary) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
        }

        let layer = if let Some(transition) = transition {
            let (mut outgoing, incoming) = transition.layers(view);
            let before = ImageView::new(view, transition.size, ratio, transition.previous.angle)
                .quad(transition.previous, outgoing);
            // Drawing two half-transparent photos exposes the background at
            // mid-fade. Keep the first opaque where the next covers it completely.
            if transition.opaque
                && matches!(
                    transition.style,
                    TransitionStyle::Fade | TransitionStyle::Zoom
                )
                && image.quad(self, incoming).covers(&before)
            {
                outgoing.opacity = 1.;
            }
            before.draw(ui, transition.texture, outgoing);
            incoming
        } else {
            Layer::new(view)
        };
        let mut layer = layer;
        if let Some((from, started)) = &mut self.entrance {
            let now = ui.input(|i| i.time);
            let t = ((now - *started.get_or_insert(now)) / 0.18) as f32;
            if t >= 1. || ui.style().animation_time == 0. {
                self.entrance = None;
            } else {
                let left = (1. - t.max(0.)).powi(3);
                layer.scale =
                    1. - left * (1. - (from.size() / view.size()).min_elem().clamp(0.08, 1.));
                layer.offset = (from.center() - view.center()) * left;
                ui.ctx().request_repaint();
            }
        }
        self.focus = Some(self.offset / (image.rotated * self.zoom_ratio()));
        let mut quad = image.quad(self, layer);
        let mut zoom = self.zoom_ratio();
        let mut offset = self.offset;
        if self.smooth
            && !native_touch
            && !response.dragged()
            && ui.style().animation_time > 0.
            && let Some((previous, pan)) = self.shown
            && (zoom - previous).abs() > 0.0005
        {
            let k = 1. - (-ui.input(|i| i.stable_dt).clamp(0.002, 0.05) * 34.).exp();
            zoom = previous + (zoom - previous) * k;
            offset = pan + (offset - pan) * k;
            let limit = image.pan_limit(zoom);
            quad.half = image.image * (zoom * 0.5 * layer.scale);
            quad.center = view.center() + offset.clamp(-limit, limit) + layer.offset;
            ui.ctx().request_repaint();
        }

        self.last = Some((quad, view, texture));
        if touch_allowed
            && !native_touch
            && response.hovered()
            && ui.input(|i| i.pointer.button_down(egui::PointerButton::Middle))
            && let Some(p) = response.hover_pos()
            && quad.contains(p)
        {
            let mut peek = self.clone();
            peek.actual_at(&image, p);
            quad = image.quad(&peek, layer);
        }
        self.background(ui, quad, layer);
        self.detail.paint(ui, &quad, layer, texture, detail);
        if touch_allowed && layer.opacity >= 1. {
            self.navigator(ui, &image, texture);
        }
        self.shown = Some((zoom, offset));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, "Image"));
        if response.clicked_by(egui::PointerButton::Primary) {
            response.request_focus();
        }
        let on_photo = |p| layer.opacity > 0. && layer.clip.contains(p) && quad.contains(p);
        let menu = if let TouchGesture::Single {
            start,
            last,
            started_at,
            moved: false,
            ..
        } = self.touch
            && on_photo(start)
            && on_photo(last)
        {
            // A stationary finger may send no further events. Wake once at the
            // deadline and use the actual contact, even without mouse emulation.
            let remaining = HOLD_SECONDS - (ui.input(|i| i.time) - started_at);
            if remaining > 0. {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(remaining));
                None
            } else {
                self.last_tap = None;
                self.touch = TouchGesture::Menu;
                Some(start)
            }
        } else if response.clicked_by(egui::PointerButton::Secondary) && !native_touch {
            response.interact_pointer_pos().filter(|&pos| on_photo(pos))
        } else {
            None
        };
        (response, menu, swipe)
    }

    pub(crate) fn holding_menu(&self) -> bool {
        matches!(self.touch, TouchGesture::Menu)
    }

    fn actual_at(&mut self, image: &ImageView, p: Pos2) {
        self.zoom_around(self.zoom_ratio().recip(), image.view.center(), p, p);
        self.set_zoom(1.);
        let limit = image.pan_limit(1.);
        self.offset = self.offset.clamp(-limit, limit);
    }
    fn pointer_input(&mut self, ui: &egui::Ui, response: &egui::Response, view: Rect) {
        if response.hovered() {
            let (scroll, pinch, pointer) = ui.input(|input| {
                (
                    input.raw_scroll_delta.y,
                    input.zoom_delta(),
                    input.pointer.hover_pos(),
                )
            });
            let factor = if (pinch - 1.).abs() > f32::EPSILON {
                pinch
            } else {
                (scroll * 0.003).exp()
            };
            if factor != 1.0 {
                if let Some(pointer) = pointer {
                    self.zoom_around(factor, view.center(), pointer, pointer);
                } else {
                    self.step_zoom(factor);
                }
            }
        }
        if response.dragged_by(egui::PointerButton::Primary) && !ui.input(|i| i.modifiers.alt) {
            self.offset += response.drag_delta();
        }
    }

    fn zoom_around(&mut self, factor: f32, view_center: Pos2, before: Pos2, after: Pos2) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let old_zoom = self.zoom_ratio();
        if factor != 1. {
            self.set_zoom(old_zoom * factor);
        }
        self.offset = (after - view_center)
            + (self.offset - (before - view_center)) * (self.zoom_ratio() / old_zoom);
    }

    fn touch_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        image: &ImageView,
        touch_allowed: bool,
        can_pan: bool,
    ) -> Option<Swipe> {
        let view = image.view;
        let (active, focused, now, pinch, events) = ui.input(|input| {
            let events = input.events.iter().filter_map(|event| match *event {
                egui::Event::Touch {
                    device_id,
                    id,
                    phase,
                    pos,
                    ..
                } => Some(((device_id, id), phase, pos)),
                _ => None,
            });
            (
                input.any_touches(),
                input.focused,
                input.time,
                input.multi_touch(),
                events.collect::<Vec<_>>(),
            )
        });
        if self.holding_menu() {
            if !active {
                self.touch = TouchGesture::Idle;
            }
            return None;
        }
        if !touch_allowed || !focused || !response.enabled() {
            self.last_tap = None;
            self.touch = if active {
                TouchGesture::Suppressed
            } else {
                TouchGesture::Idle
            };
            return None;
        }

        let navigator = self.navigator_target(image);
        let starts_on_canvas = |pos| {
            !navigator.is_some_and(|r| r.contains(pos))
                && response.interact_rect.contains(pos)
                && ui
                    .ctx()
                    .layer_id_at(pos)
                    .is_none_or(|layer| layer == response.layer_id)
        };
        let mut swipe = None;
        for (contact, phase, pos) in events {
            match phase {
                egui::TouchPhase::Start => {
                    self.touch = match self.touch {
                        TouchGesture::Idle if starts_on_canvas(pos) => TouchGesture::Single {
                            contact,
                            start: pos,
                            last: pos,
                            started_at: now,
                            pan: can_pan,
                            moved: false,
                        },
                        TouchGesture::Single { contact: first, .. }
                            if first != contact
                                && first.0 == contact.0
                                && starts_on_canvas(pos) =>
                        {
                            TouchGesture::Pinch
                        }
                        _ => TouchGesture::Suppressed,
                    };
                    if !matches!(self.touch, TouchGesture::Single { .. }) {
                        self.last_tap = None;
                    }
                }
                egui::TouchPhase::Move | egui::TouchPhase::End => {
                    let ending = phase == egui::TouchPhase::End;
                    if let TouchGesture::Single {
                        contact: first,
                        start,
                        ref mut last,
                        started_at,
                        pan,
                        ref mut moved,
                    } = self.touch
                        && first == contact
                    {
                        let pan_from = if *moved { *last } else { start };
                        if pos.distance(start) > TOUCH_SLOP {
                            *moved = true;
                            self.last_tap = None;
                        }
                        if pan && *moved {
                            self.offset += pos - pan_from;
                        }
                        *last = pos;
                        let dragged = *moved;
                        if ending {
                            let previous = self.last_tap.take();
                            if now - started_at <= 0.25
                                && !dragged
                                && image.quad(self, Layer::new(view)).contains(pos)
                            {
                                if previous.is_some_and(|(time, at)| {
                                    now - time <= 0.38 && pos.distance(at) <= 30.
                                }) {
                                    self.toggle_zoom(image, pos, true);
                                } else {
                                    self.last_tap = Some((now, pos));
                                }
                            } else if !pan && now - started_at <= 0.9 {
                                swipe = horizontal_swipe(pos - start, view.width());
                            }
                            self.touch = TouchGesture::Idle;
                        }
                    } else if ending && matches!(self.touch, TouchGesture::Pinch) {
                        self.touch = TouchGesture::Suppressed;
                    }
                }
                egui::TouchPhase::Cancel => {
                    self.touch = TouchGesture::Suppressed;
                    self.last_tap = None;
                    swipe = None;
                }
            }
        }
        if matches!(self.touch, TouchGesture::Pinch)
            && let Some(pinch) = pinch
            && (pinch.zoom_delta != 1. || pinch.translation_delta != Vec2::ZERO)
        {
            self.zoom_around(
                pinch.zoom_delta,
                view.center(),
                pinch.center_pos - pinch.translation_delta,
                pinch.center_pos,
            );
        }
        if !active {
            self.touch = TouchGesture::Idle;
        }
        swipe
    }
}

fn horizontal_swipe(delta: Vec2, view_width: f32) -> Option<Swipe> {
    let minimum = (view_width * 0.12).clamp(52., 96.);
    (delta.x.abs() >= minimum && delta.x.abs() >= delta.y.abs() * 1.5).then_some(if delta.x < 0. {
        Swipe::Next
    } else {
        Swipe::Previous
    })
}

fn normalize_angle(value: f32) -> f32 {
    (value + 180.).rem_euclid(360.) - 180.
}

pub(crate) fn oriented_size((width, height): (u32, u32), angle: f32) -> (u32, u32) {
    match normalize_angle(angle) {
        0. | -180. => (width, height),
        90. | -90. => (height, width),
        angle => {
            let (sin, cos) = f64::from(angle).to_radians().sin_cos();
            let (width, height) = (f64::from(width), f64::from(height));
            (
                (width * cos.abs() + height * sin.abs()).ceil() as u32,
                (width * sin.abs() + height * cos.abs()).ceil() as u32,
            )
        }
    }
}

/// Full-resolution pixels for transfer. Quarter turns are exact. Interpolated
/// angles use premultiplied alpha so transparent edges stay clean.
pub fn oriented_pixels(source: &RgbaImage, angle: f32) -> Result<RgbaImage, String> {
    let angle = normalize_angle(angle);
    match angle {
        0. => Ok(source.clone()),
        90. => Ok(image::imageops::rotate90(source)),
        -90. => Ok(image::imageops::rotate270(source)),
        -180. => Ok(image::imageops::rotate180(source)),
        _ => {
            let (sin, cos) = f64::from(angle).to_radians().sin_cos();
            let (width, height) = (f64::from(source.width()), f64::from(source.height()));
            let (output_width, output_height) = oriented_size(source.dimensions(), angle);
            if u64::from(output_width) * u64::from(output_height) > 100_000_000 {
                return Err(
                    "The rotated result is too large. Reset rotation and try again.".into(),
                );
            }
            Ok(RgbaImage::from_fn(output_width, output_height, |x, y| {
                let x = f64::from(x) + 0.5 - f64::from(output_width) / 2.;
                let y = f64::from(y) + 0.5 - f64::from(output_height) / 2.;
                let source_x = x * cos + y * sin + width / 2. - 0.5;
                let source_y = -x * sin + y * cos + height / 2. - 0.5;
                sample(source, source_x, source_y)
            }))
        }
    }
}

pub(crate) fn sample(image: &RgbaImage, x: f64, y: f64) -> Rgba<u8> {
    let (left, top) = (x.floor(), y.floor());
    let mut channels = [0.; 4];
    for (row, weight_y) in [(top, 1. - (y - top)), (top + 1., y - top)] {
        for (column, weight_x) in [(left, 1. - (x - left)), (left + 1., x - left)] {
            if row < 0.
                || column < 0.
                || row >= f64::from(image.height())
                || column >= f64::from(image.width())
            {
                continue;
            }
            let pixel = image.get_pixel(column as u32, row as u32);
            let weight = weight_x * weight_y * f64::from(pixel[3]);
            for index in 0..3 {
                channels[index] += f64::from(pixel[index]) * weight;
            }
            channels[3] += weight;
        }
    }
    let alpha = channels[3];
    if alpha <= f64::EPSILON {
        return Rgba([0; 4]);
    }
    Rgba([
        (channels[0] / alpha).round() as u8,
        (channels[1] / alpha).round() as u8,
        (channels[2] / alpha).round() as u8,
        alpha.round() as u8,
    ])
}

#[cfg(test)]
pub(crate) mod touch_events {
    use eframe::egui::{self, Pos2, TouchPhase};

    pub(crate) fn touch(id: u64, phase: TouchPhase, pos: Pos2) -> egui::Event {
        egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        }
    }

    pub(crate) fn primary_touch(phase: TouchPhase, pos: Pos2) -> Vec<egui::Event> {
        let mut events = vec![touch(1, phase, pos)];
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        match phase {
            TouchPhase::Start => events.extend([egui::Event::PointerMoved(pos), button(true)]),
            TouchPhase::Move => events.push(egui::Event::PointerMoved(pos)),
            TouchPhase::End => events.extend([button(false), egui::Event::PointerGone]),
            TouchPhase::Cancel => events.push(egui::Event::PointerGone),
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::touch_events::{primary_touch, touch};
    use super::*;
    use egui::{TouchPhase, pos2, vec2};

    #[derive(Default)]
    struct TouchCanvas {
        ctx: egui::Context,
        canvas: Canvas,
        touch: crate::touch::TouchInput,
    }

    #[test]
    fn transitions_preserve_the_previous_layer_only_under_full_coverage() {
        let frame = Quad {
            center: Pos2::ZERO,
            half: egui::vec2(300., 200.),
            sin: 0.,
            cos: 1.,
        };
        assert!(frame.covers(&frame));
        assert!(
            !Quad {
                center: egui::pos2(1., 0.),
                ..frame
            }
            .covers(&frame)
        );
        assert!(
            !Quad {
                sin: 1.,
                cos: 0.,
                ..frame
            }
            .covers(&frame)
        );
        assert!(
            Quad {
                half: egui::vec2(200., 300.),
                sin: 1.,
                cos: 0.,
                ..frame
            }
            .covers(&frame)
        );
    }

    #[test]
    fn fit_axes_follow_rotation_and_picker_tracks_full_resolution() {
        let mut v = TouchCanvas::default();
        v.canvas.fit_axis(true);
        v.frame(vec![], true);
        let (quad, view, _) = v.canvas.last.unwrap();
        assert!((quad.half.x * 2. - view.width()).abs() < 0.01);
        assert_eq!(v.canvas.pixel_at(quad.center, (600, 400)), Some((300, 200)));
        assert_eq!(v.canvas.pixel_at(view.min, (600, 400)), None);
        v.canvas.rotate_by(90.);
        v.canvas.fit_axis(false);
        v.frame(vec![], true);
        let (quad, view, _) = v.canvas.last.unwrap();
        assert!((quad.half.x * 2. - view.height()).abs() < 0.01);
        let (x, y) = v
            .canvas
            .pixel_at(quad.center + vec2(0., quad.half.x * 0.5), (600, 400))
            .unwrap();
        assert!(x.abs_diff(450) <= 1 && y.abs_diff(200) <= 1);
        v.canvas.set_zoom(2.);
        v.frame(vec![], true);
        assert_eq!(v.canvas.zoom, Some(2.));
        v.canvas.fit();
        assert!(v.canvas.axis.is_none());
    }

    #[test]
    fn double_click_toggles_actual_pixels_and_middle_button_is_temporary() {
        use egui::{Event, Modifiers, PointerButton};
        let mut v = TouchCanvas::default();
        let pos = pos2(190., 150.);
        let button = |button, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        v.frame(vec![Event::PointerMoved(pos)], true);
        v.frame(vec![button(PointerButton::Middle, true)], true);
        v.frame(vec![button(PointerButton::Middle, false)], true);
        assert_eq!(v.canvas.zoom, None);
        for expected in [Some(1.), None] {
            // egui counts three clicks across buttons in a 600 ms window.
            for _ in 0..45 {
                v.frame(vec![], true);
            }
            for _ in 0..2 {
                v.frame(vec![button(PointerButton::Primary, true)], true);
                v.frame(vec![button(PointerButton::Primary, false)], true);
            }
            assert_eq!(v.canvas.zoom, expected);
            if expected.is_some() {
                assert!(v.canvas.offset.x < 0.);
            } else {
                assert_eq!(v.canvas.offset, Vec2::ZERO);
            }
        }
    }

    impl TouchCanvas {
        fn frame(&mut self, events: Vec<egui::Event>, touch_allowed: bool) -> Option<Swipe> {
            let mut swipe = None;
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300., 300.))),
                events,
                ..Default::default()
            };
            self.touch.prepare(&self.ctx, &mut input);
            let _ = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    (_, _, swipe) = self.canvas.paint(
                        ui,
                        egui::TextureId::Managed(0),
                        [600, 400],
                        None,
                        touch_allowed,
                        None,
                    );
                });
            });
            swipe
        }

        fn finger(&mut self, phase: TouchPhase, pos: Pos2) -> Option<Swipe> {
            self.frame(primary_touch(phase, pos), true)
        }
    }

    #[test]
    fn compare_magnifier_tracks_the_pointer_without_changing_the_rotated_view() {
        let ctx = egui::Context::default();
        let mut canvas = Canvas::default();
        canvas.rotate_by(45.);
        canvas.set_zoom(1.5);
        let texture = egui::TextureId::Managed(8);
        let pointer = pos2(120., 160.);
        let mut frame = |events, allowed| {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 320.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        canvas.paint(ui, texture, [600, 400], None, allowed, None);
                        if allowed {
                            canvas.linked_lens(ui, &Canvas::default());
                        }
                    });
                },
            );
            out.shapes
                .into_iter()
                .filter_map(|shape| match shape.shape {
                    egui::Shape::Mesh(mesh) if mesh.texture_id == texture => {
                        Some(mesh.vertices[0].pos)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let key = |pressed| egui::Event::Key {
            key: egui::Key::M,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let original = frame(vec![egui::Event::PointerMoved(pointer)], true);
        let magnified = frame(vec![key(true)], true);
        assert_eq!(magnified.len(), 2);
        assert!((magnified[1] - pointer - (original[0] - pointer) * 3.).length() < 0.001);
        assert_eq!(frame(vec![], false), original);
        assert_eq!(frame(vec![key(false)], true), original);
        assert_eq!(canvas.zoom, Some(1.5));
        assert_eq!(canvas.angle, 45.);
    }

    #[test]
    fn drag_stops_at_each_edge_and_recenters_as_the_view_changes() {
        let ctx = egui::Context::default();
        let texture = egui::TextureId::Managed(0);
        let mut canvas = Canvas::default();
        let frame = |canvas: &mut Canvas, viewport: Vec2, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, viewport)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            canvas.paint(ui, texture, [600, 200], None, true, None);
                        });
                },
            )
            .platform_output
            .cursor_icon
        };
        let viewport = vec2(400., 300.);
        let start = pos2(200., 150.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let moved = egui::Event::PointerMoved;
        frame(&mut canvas, viewport, vec![moved(start)]);
        frame(&mut canvas, viewport, vec![button(start, true)]);
        let cursor = frame(&mut canvas, viewport, vec![moved(pos2(340., 210.))]);
        assert_eq!(canvas.offset, Vec2::ZERO);
        assert_ne!(cursor, egui::CursorIcon::Grabbing);
        frame(&mut canvas, viewport, vec![button(pos2(340., 210.), false)]);

        canvas.set_zoom(1.);
        frame(
            &mut canvas,
            viewport,
            vec![moved(start), button(start, true)],
        );
        let cursor = frame(&mut canvas, viewport, vec![moved(pos2(340., 210.))]);
        assert_eq!(cursor, egui::CursorIcon::Grabbing);
        assert_eq!(canvas.offset, vec2(100., 0.));
        frame(&mut canvas, viewport, vec![moved(pos2(40., 80.))]);
        assert_eq!(canvas.offset, vec2(-100., 0.));
        canvas.rotate_by(90.);
        frame(&mut canvas, viewport, vec![]);
        assert_eq!(canvas.offset, Vec2::ZERO);
        let end = pos2(300., 280.);
        frame(&mut canvas, viewport, vec![moved(end)]);
        assert_eq!(canvas.offset, vec2(0., 150.));
        frame(&mut canvas, viewport, vec![button(end, false)]);
        frame(&mut canvas, vec2(400., 520.), vec![]);
        assert_eq!(canvas.offset, vec2(0., 40.));
        canvas.set_zoom(0.5);
        frame(&mut canvas, viewport, vec![]);
        assert_eq!(canvas.offset, Vec2::ZERO);
    }

    #[test]
    fn tilted_image_pan_limits_use_rotated_dimensions_in_screen_points() {
        let view = Rect::from_min_size(pos2(20., 40.), vec2(300., 250.));
        let geometry = ImageView::new(view, [600, 200], 2., 45.);
        let limit = geometry.pan_limit(1.);
        assert_eq!(limit.x, 0.);
        assert!((limit.y - (400. / 2_f32.sqrt() - 250.) / 2.).abs() < 0.001);
        assert_eq!(geometry.pan_limit(geometry.fit_zoom()), Vec2::ZERO);
    }

    #[test]
    fn touch_swipes_browse_at_fit_and_pan_when_zoomed() {
        let mut view = TouchCanvas::default();
        view.frame(vec![], true);
        let left = pos2(75., 150.);
        let right = pos2(225., 147.);
        for (start, end, direction) in [(right, left, Swipe::Next), (left, right, Swipe::Previous)]
        {
            assert_eq!(view.finger(TouchPhase::Start, start), None);
            assert_eq!(view.finger(TouchPhase::Move, end), None);
            assert_eq!(view.finger(TouchPhase::End, end), Some(direction));
            assert_eq!(view.canvas.offset, Vec2::ZERO);
        }

        // A small zoom above Fit can still fit the viewport, including its margins.
        view.canvas.set_zoom(view.canvas.zoom_ratio() * 1.02);
        view.finger(TouchPhase::Start, right);
        view.finger(TouchPhase::Move, left);
        assert_eq!(view.finger(TouchPhase::End, left), Some(Swipe::Next));
        assert_eq!(view.canvas.offset, Vec2::ZERO);

        view.canvas.set_zoom(0.6);
        view.finger(TouchPhase::Start, right);
        view.finger(TouchPhase::Move, left);
        assert_eq!(view.finger(TouchPhase::End, left), None);
        assert!(view.canvas.offset.x < 0. && view.canvas.offset.x > (left - right).x);
        assert_eq!(view.canvas.offset.y, 0.);
        view.canvas.fit();

        view.canvas.set_zoom(2.);
        view.finger(TouchPhase::Start, right);
        view.finger(TouchPhase::Move, right - vec2(8., 2.));
        assert_eq!(view.canvas.offset, Vec2::ZERO, "a hold should not pan");
        view.finger(TouchPhase::Move, left);
        assert_eq!(view.finger(TouchPhase::End, left), None);
        assert_eq!(view.canvas.offset, left - right);
    }

    #[test]
    fn double_tap_zooms_about_finger_and_restores_fit() {
        let mut view = TouchCanvas::default();
        view.frame(vec![], true);
        let at = pos2(195., 150.);
        let tap = |v: &mut TouchCanvas, pos| {
            v.finger(TouchPhase::Start, pos);
            assert_eq!(v.finger(TouchPhase::End, pos), None);
        };
        tap(&mut view, pos2(90., 150.));
        tap(&mut view, at);
        assert_eq!(view.canvas.zoom, None);
        tap(&mut view, at);
        assert!(view.canvas.offset.x < 0.);
        assert!(view.canvas.zoom.is_some());
        tap(&mut view, at);
        tap(&mut view, at);
        assert_eq!(view.canvas.zoom, None);
        assert_eq!(view.canvas.offset, Vec2::ZERO);
    }

    #[test]
    fn touchscreen_pinch_zooms_around_both_fingers_without_swiping() {
        let mut view = TouchCanvas::default();
        view.frame(vec![], true);
        let fit = view.canvas.zoom_ratio();
        let left = pos2(100., 145.);
        let right = pos2(200., 145.);
        view.finger(TouchPhase::Start, left);
        view.frame(vec![touch(2, TouchPhase::Start, right)], true);
        let mut spread = primary_touch(TouchPhase::Move, pos2(50., 145.));
        spread.push(touch(2, TouchPhase::Move, pos2(250., 145.)));
        assert_eq!(view.frame(spread, true), None);
        assert!((view.canvas.zoom_ratio() - fit * 2.).abs() < 1e-6);
        assert!(view.canvas.offset.x.abs() < 1e-6);

        let mut contract = primary_touch(TouchPhase::Move, left);
        contract.push(touch(2, TouchPhase::Move, right));
        assert_eq!(view.frame(contract, true), None);
        assert!((view.canvas.zoom_ratio() - fit).abs() < 1e-6);
        assert_eq!(view.finger(TouchPhase::End, left), None);
        let end = pos2(55., 145.);
        assert_eq!(
            view.frame(vec![touch(2, TouchPhase::Move, end)], true),
            None
        );
        assert_eq!(view.frame(vec![touch(2, TouchPhase::End, end)], true), None);
        assert_eq!(view.finger(TouchPhase::Start, right), None);
        assert_eq!(view.finger(TouchPhase::End, end), Some(Swipe::Next));
    }

    #[test]
    fn cancelled_or_blocked_touches_do_not_navigate() {
        let mut view = TouchCanvas::default();
        view.frame(vec![], true);
        let start = pos2(225., 150.);
        let end = pos2(75., 150.);
        view.finger(TouchPhase::Start, start);
        view.finger(TouchPhase::Move, end);
        assert_eq!(view.finger(TouchPhase::Cancel, end), None);

        view.frame(primary_touch(TouchPhase::Start, start), false);
        assert_eq!(view.finger(TouchPhase::Move, end), None);
        assert_eq!(view.finger(TouchPhase::End, end), None);
        view.finger(TouchPhase::Start, pos2(150., 225.));
        assert_eq!(view.finger(TouchPhase::End, pos2(150., 75.)), None);
        assert_eq!(view.canvas.offset, Vec2::ZERO);
    }

    #[test]
    fn context_click_only_hits_the_displayed_quadrilateral() {
        let ctx = egui::Context::default();
        let mut canvas = Canvas {
            angle: 45.,
            ..Default::default()
        };
        let frame = |canvas: &mut Canvas, events| {
            let mut hit = None;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(300., 300.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        (_, hit, _) = canvas.paint(
                            ui,
                            egui::TextureId::Managed(0),
                            [120, 80],
                            None,
                            true,
                            None,
                        );
                    });
                },
            );
            hit.is_some()
        };
        let secondary_click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };

        frame(&mut canvas, vec![]);
        for (pos, expected_hit) in [
            (egui::pos2(150., 150.), true),
            (egui::pos2(100., 100.), false),
            (egui::pos2(20., 20.), false),
        ] {
            assert!(!frame(
                &mut canvas,
                vec![egui::Event::PointerMoved(pos), secondary_click(pos, true)]
            ));
            assert_eq!(
                frame(&mut canvas, vec![secondary_click(pos, false)]),
                expected_hit,
                "wrong hit result at {pos:?}"
            );
        }
        assert_eq!(canvas.offset, Vec2::ZERO);
    }

    #[test]
    fn view_transform_never_changes_source_and_quarter_turn_is_exact() {
        let image = RgbaImage::from_fn(3, 2, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        let quarter = oriented_pixels(&image, 90.).unwrap();
        assert_eq!(quarter.dimensions(), (2, 3));
        assert_eq!(quarter.get_pixel(1, 0), image.get_pixel(0, 0));
        let tilted = oriented_pixels(&image, 45.).unwrap();
        assert_eq!(tilted.dimensions(), (4, 4));
        assert!(tilted.pixels().any(|pixel| pixel[3] == 0));
        assert_eq!(image.dimensions(), (3, 2));
    }
}

#[test]
fn locked_zoom_restores_relative_pan_and_peek_does_not_reset_it() {
    let ctx = egui::Context::default();
    let mut view = Canvas {
        zoom: Some(2.),
        focus: Some(Vec2::new(0.1, -0.125)),
        ..Default::default()
    }
    .locked(true);
    let paint = |canvas: &mut Canvas, peek| {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(225., 180.))),
                events: vec![egui::Event::Key {
                    key: egui::Key::Q,
                    physical_key: None,
                    pressed: peek,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    canvas.paint(ui, egui::TextureId::User(7), [1000, 800], None, true, None);
                });
            },
        );
    };
    paint(&mut view, false);
    assert_eq!(view.offset, Vec2::new(200., -200.));
    paint(&mut view, true);
    assert!(view.last.is_none());
    paint(&mut view, false);
    assert!(view.last.is_some());
    assert_eq!(view.offset, Vec2::new(200., -200.));
    assert_eq!(view.zoom_ratio(), 2.);
    let mut centered = view.locked(false);
    paint(&mut centered, false);
    assert_eq!(centered.zoom_ratio(), 2.);
    assert_eq!(centered.offset, Vec2::ZERO);
    view.fit();
    assert!(view.locked(true).focus.is_none());
}
