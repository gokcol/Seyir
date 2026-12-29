//! Drawing controls shared by the viewer, dialogs and sidebars.
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

#[path = "action_button.rs"]
mod action_button;
pub(crate) use action_button::ActionButton;

#[derive(Clone, Copy)]
pub(crate) enum Glyph {
    Lock(bool),
    Folder,
    Drive,
    Cloud,
    Home,
    Picks,
    Star(bool),
    Image,
    Info,
    Up,
    Refresh,
    Copy,
    Reveal,
    Check,
    Chevron,
    Down,
    Settings,
    Save,
    Export,
    Close,
    Crop,
    MoveLayer,
    Resize,
    Percent,
    Interface,
    Keyboard,
    Play,
    Pause,
    Light,
    Blur,
    Pixelate,
    Heal,
    Vector,
    Watermark,
    ColorPop,
    ReplaceColor,
    Spotlight,
    Stamp,
    Transparency,
    TurnRight,
    Plus,
    Smile,
    Rectangle,
    Ellipse,
    Polygon,
    Lasso,
    NewSelection,
    AddSelection,
    SubtractSelection,
    IntersectSelection,
    Color,
    Fill,
    Detail,
    Enhance,
    Greyscale,
    Pin,
    Swap,
    Eye,
    Winner,
    Previous,
    Next,
    Undo,
    Redo,
    Reject,
    Filter,
    Grid,
    Collage,
    Text,
    More,
    List,
    Stack,
    AddLayer,
    Covers,
    SortName,
    Rename,
    Paste,
    Mail,
    Trash,
}

/// Use the empty preview slot. Both upper corners can already be occupied
/// by selection, Pick and saved-edit markers.
pub(crate) fn cloud_preview(ui: &egui::Ui, preview: Rect) {
    let v = ui.visuals();
    let (fill, ink) =
        crate::theme::selected_tool_colors(v.panel_fill, v.selection.stroke.color, v.text_color());
    let side = preview.size().min_elem().min(32.);
    let badge = Rect::from_center_size(preview.center(), Vec2::splat(side));
    ui.painter().rect_filled(badge, 8, fill);
    glyph(ui, badge.shrink(side * 0.16), Glyph::Cloud, ink);
}

pub(crate) fn glyph(ui: &egui::Ui, rect: Rect, kind: Glyph, ink: Color32) {
    let painter = ui.painter();
    let scale = rect.size().min_elem() / 20.;
    let pos = |x: f32, y: f32| rect.center() + Vec2::new(x, y) * scale;
    let stroke = Stroke::new(1.5 * scale, ink);
    let line = |points: &[(f32, f32)]| {
        painter.line(points.iter().map(|&(x, y)| pos(x, y)).collect(), stroke);
    };
    match kind {
        Glyph::Pixelate => {
            for (i, level) in [0.4, 0.7, 1., 1., 0.25, 0.6, 0.55, 0.85, 0.32]
                .into_iter()
                .enumerate()
            {
                painter.rect_filled(
                    Rect::from_center_size(
                        pos((i % 3) as f32 * 6. - 6., (i / 3) as f32 * 6. - 6.),
                        Vec2::splat(5. * scale),
                    ),
                    1.,
                    ink.gamma_multiply(level),
                );
            }
        }
        Glyph::Heal => {
            // Rounded ends of a crossed dressing with a perforated centre.
            painter.line_segment([pos(-4., 4.), pos(4., -4.)], Stroke::new(8. * scale, ink));
            for (x, y) in [
                (-1., -1.),
                (1., 1.),
                (-3., 1.),
                (-1., 3.),
                (1., -3.),
                (3., -1.),
            ] {
                painter.circle_filled(pos(x, y), 0.75 * scale, ui.visuals().window_fill);
            }
        }
        Glyph::Vector => {
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [pos(-7., 6.), pos(-4., -10.), pos(4., 10.), pos(7., -6.)],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            for (x, y) in [(-7., 6.), (7., -6.)] {
                painter.rect_filled(
                    Rect::from_center_size(pos(x, y), Vec2::splat(4. * scale)),
                    1.,
                    ink,
                );
            }
        }
        Glyph::Watermark => {
            painter.rect_stroke(
                Rect::from_min_max(pos(-8., -6.), pos(8., 6.)),
                2.,
                stroke,
                egui::StrokeKind::Inside,
            );
            line(&[(-5., -2.), (-3., 2.), (0., -1.), (3., 2.), (5., -2.)]);
        }
        Glyph::ColorPop => {
            for (x, y) in [(-3.6, 2.7), (3.6, 2.7)] {
                painter.circle_stroke(pos(x, y), 4.5 * scale, stroke);
            }
            painter.circle_filled(pos(0., -3.5), 5. * scale, ink);
        }
        Glyph::ReplaceColor => {
            painter.circle_filled(pos(-5., -4.5), 3. * scale, ink);
            painter.circle_stroke(pos(5., 4.5), 3. * scale, stroke);
            line(&[(0., -5.), (7., -5.), (4., -8.)]);
            line(&[(0., 5.), (-7., 5.), (-4., 8.)]);
        }
        Glyph::Spotlight => {
            painter.circle_stroke(pos(0., 0.), 8. * scale, stroke);
            painter.circle_filled(pos(0., 0.), 4.4 * scale, ink);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                painter.circle_filled(pos(6.2 * a.sin(), 6.2 * a.cos()), 0.55 * scale, ink);
            }
        }
        Glyph::Stamp => {
            painter.circle_stroke(pos(0., -4.5), 3.2 * scale, stroke);
            line(&[
                (-2., -2.),
                (-2., 1.),
                (-7., 2.),
                (-7., 5.),
                (7., 5.),
                (7., 2.),
                (2., 1.),
                (2., -2.),
            ]);
            line(&[(-7., 8.), (7., 8.)]);
        }
        Glyph::Transparency => {
            for j in 0..4 {
                for i in 0..4 {
                    let p = pos(-8. + i as f32 * 4., -8. + j as f32 * 4.);
                    painter.rect_filled(
                        Rect::from_min_size(p, Vec2::splat(scale * 4.)),
                        0,
                        if (i + j) % 2 == 0 {
                            ink
                        } else {
                            ink.gamma_multiply(0.22)
                        },
                    );
                }
            }
        }
        Glyph::Cloud => {
            // A single continuous contour stays legible on small thumbnails.
            for [(a, b), (c, d), (e, f), (g, h)] in [
                [(-5., 6.), (-10., 6.), (-11., -1.5), (-5.6, -2.)],
                [(-5.6, -2.), (-4.3, -9.), (4.6, -9.), (5.5, -1.5)],
                [(5.5, -1.5), (10.5, -1.2), (10.4, 6.), (5., 6.)],
            ] {
                painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    [pos(a, b), pos(c, d), pos(e, f), pos(g, h)],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
            line(&[(-5., 6.), (5., 6.)]);
        }
        Glyph::Drive => {
            line(&[(-8., 2.), (-5.5, -6.), (5.5, -6.), (8., 2.)]);
            painter.rect_stroke(
                Rect::from_min_max(pos(-8., 1.), pos(8., 7.)),
                2,
                stroke,
                egui::StrokeKind::Middle,
            );
            painter.circle_filled(pos(4.5, 4.), scale, ink);
        }
        Glyph::Home => {
            line(&[(-9., 0.), (0., -8.), (9., 0.)]);
            line(&[
                (-6.5, -2.),
                (-6.5, 7.),
                (-2., 7.),
                (-2., 2.),
                (2., 2.),
                (2., 7.),
                (6.5, 7.),
                (6.5, -2.),
            ]);
        }
        Glyph::NewSelection => {
            for x in [-1., 1.] {
                for y in [-1., 1.] {
                    line(&[(x * 3., y * 7.), (x * 7., y * 7.), (x * 7., y * 3.)]);
                }
            }
        }
        Glyph::AddSelection | Glyph::SubtractSelection | Glyph::IntersectSelection => {
            let a = Rect::from_min_max(pos(-8., -8.), pos(3., 3.));
            let b = Rect::from_min_max(pos(-3., -3.), pos(8., 8.));
            if matches!(kind, Glyph::IntersectSelection) {
                painter.rect_filled(a.intersect(b), 1., ink);
                painter.rect_stroke(b, 2., stroke, egui::StrokeKind::Inside);
            } else {
                painter.rect_filled(a, 2., ink.gamma_multiply(0.20));
                line(&[(1., 6.), (9., 6.)]);
                if matches!(kind, Glyph::AddSelection) {
                    line(&[(5., 2.), (5., 10.)]);
                }
            }
            painter.rect_stroke(a, 2., stroke, egui::StrokeKind::Inside);
        }
        Glyph::Swap => {
            line(&[(-8., -3.5), (7.5, -3.5), (4., -7.)]);
            line(&[(8., 3.5), (-7.5, 3.5), (-4., 7.)]);
        }
        Glyph::Lock(locked) => {
            painter.rect_stroke(
                Rect::from_min_max(pos(-6., -1.), pos(6., 8.)),
                2.,
                stroke,
                egui::StrokeKind::Middle,
            );
            line(&[
                (-4., -1.),
                (-4., -5.),
                (-3., -7.),
                (-1., -8.),
                (1., -8.),
                (3., -7.),
                (4., -5.),
                (4., if locked { -1. } else { -4. }),
            ]);
            line(&[(0., 2.), (0., 5.)]);
        }
        Glyph::Pin => {
            line(&[
                (-4.5, -8.),
                (4.5, -8.),
                (3.5, -2.),
                (6.5, 1.),
                (6.5, 2.),
                (-6.5, 2.),
                (-6.5, 1.),
                (-3.5, -2.),
                (-4.5, -8.),
            ]);
            line(&[(0., 2.), (0., 8.5)]);
        }
        Glyph::Eye => crate::chrome::paint_eye(painter, rect.center(), scale, ink),
        Glyph::Winner => {
            line(&[
                (-5., -7.5),
                (5., -7.5),
                (4.6, -1.),
                (3., 1.),
                (0., 2.5),
                (-3., 1.),
                (-4.6, -1.),
                (-5., -7.5),
            ]);
            for s in [-1., 1.] {
                line(&[
                    (5. * s, -5.5),
                    (8.5 * s, -5.5),
                    (8. * s, -2.),
                    (6. * s, 0.),
                    (4. * s, 0.),
                ]);
            }
            line(&[(0., 2.5), (0., 7.)]);
            line(&[(-4., 7.5), (4., 7.5)]);
        }
        Glyph::Previous => line(&[(3., -6.), (-3., 0.), (3., 6.)]),
        Glyph::Next => line(&[(-3., -6.), (3., 0.), (-3., 6.)]),
        Glyph::Undo | Glyph::Redo => {
            let direction = if matches!(kind, Glyph::Undo) { 1. } else { -1. };
            let arrow = |points: &[(f32, f32)]| {
                line(
                    &points
                        .iter()
                        .map(|&(x, y)| (x * direction, y))
                        .collect::<Vec<_>>(),
                )
            };
            arrow(&[(-3., -7.), (-7.5, -3.), (-3., 1.)]);
            arrow(&[
                (-7., -3.),
                (3., -3.),
                (6., -1.5),
                (7., 1.5),
                (6., 4.5),
                (3., 6.),
                (-1., 6.),
            ]);
        }
        Glyph::Reject => {
            painter.circle_stroke(rect.center(), 8. * scale, stroke);
            line(&[(-3., -3.), (3., 3.)]);
            line(&[(-3., 3.), (3., -3.)]);
        }
        Glyph::Filter => {
            for (y, x) in [(-5., -3.), (0., 3.), (5., -1.)] {
                line(&[(-8., y), (x - 2., y)]);
                painter.circle_stroke(pos(x, y), 1.9 * scale, stroke);
                line(&[(x + 2., y), (8., y)]);
            }
        }
        Glyph::AddLayer => {
            line(&[(-2., -8.), (5., -4.5), (-2., -1.), (-9., -4.5), (-2., -8.)]);
            line(&[(-9., -0.5), (-2., 3.), (1., 1.5)]);
            line(&[(-9., 3.5), (-2., 7.), (1., 5.5)]);
            line(&[(3., 4.), (9., 4.)]);
            line(&[(6., 1.), (6., 7.)]);
        }
        Glyph::Stack => {
            line(&[(0., -8.), (8., -4.), (0., 0.), (-8., -4.), (0., -8.)]);
            for y in [0., 4.] {
                line(&[(-8., y), (0., y + 4.), (8., y)]);
            }
        }
        Glyph::List => {
            for y in [-6., 0., 6.] {
                painter.circle_filled(pos(-7., y), 1.2 * scale, ink);
                line(&[(-3., y), (8., y)]);
            }
        }
        Glyph::Covers => {
            painter.rect_stroke(
                Rect::from_min_max(pos(-8., -7.), pos(8., 7.)),
                2,
                stroke,
                egui::StrokeKind::Middle,
            );
            line(&[(2., -7.), (2., 7.)]);
            line(&[(2., 0.), (8., 0.)]);
            line(&[(-8., 4.), (-4., 0.), (2., 5.)]);
            painter.circle_filled(pos(-2., -3.), 1.2 * scale, ink);
        }
        Glyph::SortName => {
            line(&[(-8., -1.), (-5., -8.), (-2., -1.)]);
            line(&[(-7., -3.), (-3., -3.)]);
            line(&[(-8., 2.), (-2., 2.), (-8., 8.), (-2., 8.)]);
            line(&[(5., -7.), (5., 7.)]);
            line(&[(2., 4.), (5., 7.), (8., 4.)]);
        }
        Glyph::More => {
            for x in [-6., 0., 6.] {
                painter.circle_filled(pos(x, 0.), 1.65 * scale, ink);
            }
        }
        Glyph::Text => {
            line(&[(-7., -4.), (-7., -7.), (7., -7.), (7., -4.)]);
            line(&[(0., -7.), (0., 7.)]);
            line(&[(-3., 7.), (3., 7.)]);
        }
        Glyph::Collage => crate::chrome::paint_collage(painter, rect, ink),
        Glyph::Grid => {
            for x in [-4.5, 4.5] {
                for y in [-4.5, 4.5] {
                    painter.rect_stroke(
                        Rect::from_center_size(pos(x, y), Vec2::splat(6. * scale)),
                        1,
                        stroke,
                        egui::StrokeKind::Middle,
                    );
                }
            }
        }
        Glyph::Rename => {
            line(&[
                (-7., 7.),
                (-6., 2.5),
                (4., -7.5),
                (7.5, -4.),
                (-2.5, 6.),
                (-7., 7.),
            ]);
            line(&[(1.5, -5.), (5., -1.5)]);
            line(&[(0., 7.), (8., 7.)]);
        }
        Glyph::Paste => {
            line(&[
                (-3., -6.),
                (-7., -6.),
                (-7., 8.),
                (7., 8.),
                (7., -6.),
                (3., -6.),
            ]);
            painter.rect_stroke(
                Rect::from_min_max(pos(-3., -8.), pos(3., -4.)),
                1,
                stroke,
                egui::StrokeKind::Middle,
            );
            line(&[(-3., 0.), (3., 0.)]);
            line(&[(-3., 4.), (1., 4.)]);
        }
        Glyph::Mail => {
            painter.rect_stroke(
                Rect::from_min_max(pos(-8., -6.), pos(8., 6.)),
                2,
                stroke,
                egui::StrokeKind::Middle,
            );
            line(&[(-8., -5.), (0., 1.), (8., -5.)]);
        }
        Glyph::Trash => {
            line(&[(-8., -5.), (8., -5.)]);
            line(&[(-3., -5.), (-3., -8.), (3., -8.), (3., -5.)]);
            line(&[(-6., -5.), (-5., 8.), (5., 8.), (6., -5.)]);
            for x in [-2., 2.] {
                line(&[(x, -2.), (x, 5.)]);
            }
        }
        Glyph::TurnRight => crate::chrome::Icon::Rotate.paint(painter, rect.center(), ink),
        Glyph::Rectangle => {
            painter.rect_stroke(
                Rect::from_center_size(rect.center(), egui::vec2(16., 12.) * scale),
                2.,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        Glyph::Ellipse => {
            painter.add(egui::Shape::ellipse_stroke(
                rect.center(),
                egui::vec2(8., 6.5) * scale,
                stroke,
            ));
        }
        Glyph::Lasso => {
            painter.add(egui::Shape::ellipse_stroke(
                pos(0., -2.),
                egui::vec2(8., 5.5) * scale,
                stroke,
            ));
            painter.circle_stroke(pos(-3., 3.), 2. * scale, stroke);
            line(&[(-3., 5.), (-2., 7.), (1., 8.), (5., 7.)]);
        }
        Glyph::Polygon => {
            let vertices = [(-7., -3.), (1., -8.), (8., 0.), (4., 7.), (-6., 6.)];
            painter.add(egui::Shape::closed_line(
                vertices.iter().map(|&(x, y)| pos(x, y)).collect(),
                stroke,
            ));
            for (x, y) in vertices {
                painter.circle_filled(pos(x, y), 2. * scale, ink);
            }
        }
        Glyph::Smile => {
            painter.circle_stroke(rect.center(), 8. * scale, stroke);
            for x in [-3., 3.] {
                painter.circle_filled(pos(x, -2.), scale, ink);
            }
            line(&[(-3.5, 1.5), (-2., 3.), (0., 3.5), (2., 3.), (3.5, 1.5)]);
        }
        Glyph::Plus => {
            line(&[(-7., 0.), (7., 0.)]);
            line(&[(0., -7.), (0., 7.)]);
        }
        Glyph::Blur => crate::chrome::blur_icon(painter, rect.center(), scale, ink),
        Glyph::Light => {
            painter.circle_stroke(rect.center(), 4. * scale, stroke);
            for i in 0..8 {
                let ray = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4) * scale;
                painter.line_segment(
                    [rect.center() + ray * 6.5, rect.center() + ray * 9.],
                    stroke,
                );
            }
        }
        Glyph::Fill => {
            line(&[(-8., 1.), (0., -7.), (7., 0.), (-1., 8.), (-8., 1.)]);
            line(&[(-6., -8.), (0., -2.)]);
            line(&[(-7., 1.), (6., 1.)]);
            painter.circle_filled(pos(7., 6.), 1.8 * scale, ink);
        }
        Glyph::Color => {
            for center in [pos(0., -3.5), pos(-4., 3.), pos(4., 3.)] {
                painter.circle_stroke(center, 4.7 * scale, stroke);
            }
        }
        Glyph::Detail => line(&[(-8., 7.), (0., -7.), (8., 7.), (-8., 7.)]),
        Glyph::Enhance => {
            line(&[
                (-2., -6.),
                (0., -1.),
                (5., 1.),
                (0., 3.),
                (-2., 8.),
                (-4., 3.),
                (-9., 1.),
                (-4., -1.),
                (-2., -6.),
            ]);
            line(&[(3., -6.), (9., -6.)]);
            line(&[(6., -9.), (6., -3.)]);
        }
        Glyph::Greyscale => {
            painter.circle_stroke(rect.center(), 7.5 * scale, stroke);
            let half = (0..=12)
                .map(|i| {
                    let angle = std::f32::consts::PI * (i as f32 / 12. + 0.5);
                    pos(7.5 * angle.cos(), 7.5 * angle.sin())
                })
                .collect();
            painter.add(egui::Shape::convex_polygon(half, ink, Stroke::NONE));
        }
        Glyph::Picks => crate::chrome::paint_picks(painter, rect, ink),
        Glyph::Folder => {
            line(&[
                (-8., 6.),
                (-8., -6.),
                (-2., -6.),
                (0., -4.),
                (8., -4.),
                (8., 6.),
                (-8., 6.),
            ]);
            line(&[(-8., -1.), (8., -1.)]);
        }
        Glyph::Star(saved) => {
            let points: Vec<_> = (0..10)
                .map(|i| {
                    let angle = std::f32::consts::PI * (i as f32 / 5. - 0.5);
                    let radius = if i % 2 == 0 { 9. } else { 4.1 };
                    pos(radius * angle.cos(), radius * angle.sin())
                })
                .collect();
            if saved {
                let mut mesh = egui::Mesh::default();
                mesh.colored_vertex(rect.center(), ink);
                for &point in &points {
                    mesh.colored_vertex(point, ink);
                }
                for i in 0..10 {
                    mesh.add_triangle(0, i + 1, (i + 1) % 10 + 1);
                }
                painter.add(mesh);
            }
            painter.add(egui::Shape::closed_line(points, stroke));
        }
        Glyph::Percent => {
            line(&[(-6., 7.), (6., -7.)]);
            for offset in [-4.5, 4.5] {
                painter.circle_stroke(pos(offset, offset), 2.4 * scale, stroke);
            }
        }
        Glyph::MoveLayer => {
            line(&[(-8., 0.), (8., 0.)]);
            line(&[(0., -8.), (0., 8.)]);
            for d in [-1., 1.] {
                line(&[(d * 5., -3.), (d * 8., 0.), (d * 5., 3.)]);
                line(&[(-3., d * 5.), (0., d * 8.), (3., d * 5.)]);
            }
        }
        Glyph::Resize => {
            line(&[(-7., -2.), (-7., -7.), (-2., -7.)]);
            line(&[(2., 7.), (7., 7.), (7., 2.)]);
            line(&[(-7., -7.), (7., 7.)]);
            line(&[(2., -7.), (7., -7.), (7., -2.)]);
            line(&[(-7., 2.), (-7., 7.), (-2., 7.)]);
        }
        Glyph::Image => {
            painter.rect_stroke(
                Rect::from_min_max(pos(-7., -6.5), pos(7., 6.5)),
                2,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.circle_filled(pos(3., -2.5), 1.1 * scale, ink);
            line(&[(-6., 4.), (-2., 0.), (1., 3.), (3., 1.5), (6., 4.5)]);
        }
        Glyph::Info => {
            painter.circle_stroke(rect.center(), 7. * scale, stroke);
            painter.circle_filled(pos(0., -3.1), 1.05 * scale, ink);
            line(&[(0., -0.8), (0., 3.6)]);
        }
        Glyph::Up => {
            line(&[(-5., -1.), (0., -6.), (5., -1.)]);
            line(&[(0., -6.), (0., 6.)]);
        }
        Glyph::Refresh => {
            let points: Vec<_> = (0..24)
                .map(|step| {
                    let angle = -(step as f32) * 4.9 / 23. - 0.1;
                    pos(angle.cos() * 6.5, angle.sin() * 6.5)
                })
                .collect();
            painter.line(points, stroke);
            line(&[(6.5, -5.5), (6.5, -0.5), (1.5, -0.5)]);
        }
        Glyph::Copy => {
            line(&[(-2., 3.), (-6., 3.), (-6., -7.), (1., -7.), (1., -3.)]);
            painter.rect_stroke(
                Rect::from_min_max(pos(-2., -3.), pos(6., 7.)),
                1,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        Glyph::Reveal => {
            line(&[(0., -6.), (-6., -6.), (-6., 6.), (6., 6.), (6., 0.)]);
            line(&[(1., -6.), (6., -6.), (6., -1.)]);
            line(&[(6., -6.), (-1., 1.)]);
        }
        Glyph::Check => line(&[(-6., 0.), (-1.7, 4.3), (6., -4.)]),
        Glyph::Chevron => line(&[(-2.5, -4.5), (2., 0.), (-2.5, 4.5)]),
        Glyph::Down => line(&[(-4.5, -2.), (0., 2.5), (4.5, -2.)]),
        Glyph::Settings => {
            let mut outline = Vec::with_capacity(25);
            for tooth in 0..6 {
                for (offset, radius) in [(-0.48, 5.8), (-0.29, 7.8), (0.29, 7.8), (0.48, 5.8)] {
                    let angle = std::f32::consts::TAU * (tooth as f32 + offset) / 6.;
                    let (sin, cos) = angle.sin_cos();
                    outline.push(pos(cos * radius, sin * radius));
                }
            }
            outline.push(outline[0]);
            painter.line(outline, stroke);
            painter.circle_stroke(rect.center(), 2.6 * scale, stroke);
        }
        Glyph::Save => {
            line(&[
                (-7., -7.),
                (4., -7.),
                (7., -4.),
                (7., 7.),
                (-7., 7.),
                (-7., -7.),
            ]);
            line(&[(-3., -7.), (-3., -2.), (3., -2.), (3., -7.)]);
            line(&[(-4., 7.), (-4., 1.5), (4., 1.5), (4., 7.)]);
        }
        Glyph::Export => {
            line(&[(-7., 1.), (-7., 7.), (7., 7.), (7., 1.)]);
            line(&[(-4., -3.), (0., -7.), (4., -3.)]);
            line(&[(0., -7.), (0., 3.)]);
        }
        Glyph::Close => {
            line(&[(-4.5, -4.5), (4.5, 4.5)]);
            line(&[(4.5, -4.5), (-4.5, 4.5)]);
        }
        Glyph::Crop => {
            line(&[(-4., -8.), (-4., 4.), (8., 4.)]);
            line(&[(-8., -4.), (4., -4.), (4., 8.)]);
        }
        Glyph::Keyboard => {
            painter.rect_stroke(
                Rect::from_min_max(pos(-9., -6.5), pos(9., 6.5)),
                2,
                stroke,
                egui::StrokeKind::Inside,
            );
            for y in [-3., 0.] {
                for x in [-5., -1.7, 1.7, 5.] {
                    painter.circle_filled(pos(x, y), 0.85 * scale, ink);
                }
            }
            line(&[(-3., 3.), (3., 3.)]);
        }
        Glyph::Interface => {
            painter.rect_stroke(
                Rect::from_min_max(pos(-8., -6.), pos(8., 6.)),
                2,
                stroke,
                egui::StrokeKind::Inside,
            );
            line(&[(-3., -6.), (-3., 6.)]);
        }
        Glyph::Play => line(&[(-4., -6.), (6., 0.), (-4., 6.), (-4., -6.)]),
        Glyph::Pause => {
            line(&[(-3., -5.), (-3., 5.)]);
            line(&[(3., -5.), (3., 5.)]);
        }
    }
}

/// Use the same focus, hover and touch treatment as the rest of the panel.
/// Returning the response lets non-modal panels use their own dismissal path.
pub(crate) fn close_button(ui: &mut egui::Ui) -> egui::Response {
    ui.add(ActionButton::new(Glyph::Close, "Close").compact(true))
}

/// Reserve the close target before laying out translated headings and file names.
pub(super) fn header_row(ui: &mut egui::Ui, exit: &str, title: impl FnOnce(&mut egui::Ui)) -> bool {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 0.),
        egui::Layout::right_to_left(egui::Align::Min),
        |ui| {
            let close = ui
                .add(ActionButton::new(Glyph::Close, exit).compact(true))
                .clicked();
            ui.vertical(title);
            close
        },
    )
    .inner
}

/// Route dismissal through the modal's regular Cancel/Escape handler.
pub(crate) fn dialog_header(ui: &mut egui::Ui, title: impl FnOnce(&mut egui::Ui)) {
    if header_row(ui, "Close", title) {
        ui.close();
    }
}

pub(crate) fn dialog_heading(ui: &mut egui::Ui, text: impl Into<egui::RichText>) {
    dialog_header(ui, |ui| {
        ui.heading(text);
    });
}

pub(crate) fn close_footer(ui: &mut egui::Ui) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 0.),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            if dialog_button(ui, Glyph::Check, "Close", true).clicked() {
                ui.close();
            }
        },
    );
}

pub(crate) fn dialog_title(ui: &mut egui::Ui, icon: Glyph, title: &str, subtitle: Option<&str>) {
    dialog_header(ui, |ui| {
        ui.horizontal(|ui| {
            let compact = ui.available_width() < 300.;
            ui.spacing_mut().item_spacing.x = if compact { 7. } else { 11. };
            let side = if compact { 32. } else { 40. };
            let (badge, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
            let visual = ui.visuals();
            let accent = visual.selection.stroke.color;
            let (_, ink) =
                crate::theme::selected_tool_colors(visual.panel_fill, accent, visual.text_color());
            let face = visual.selection.bg_fill;
            ui.painter().rect(
                badge,
                7,
                face,
                Stroke::new(1.0_f32, face.lerp_to_gamma(accent, 0.27)),
                egui::StrokeKind::Inside,
            );
            glyph(ui, badge.shrink(6.), icon, ink);
            let title = crate::i18n::tr(title);
            let size = crate::theme::caption_size(ui, title, 20., ui.available_width()).max(16.);
            let heading = egui::Label::new(RichText::new(title).size(size).strong()).wrap();
            if let Some(subtitle) = subtitle {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.add(heading);
                    ui.add(egui::Label::new(RichText::new(subtitle).size(12.).weak()).truncate())
                        .on_hover_text(subtitle);
                });
            } else {
                ui.add(heading);
            }
        });
    });
}

pub(crate) fn dialog_button(
    ui: &mut egui::Ui,
    icon: Glyph,
    label: &str,
    primary: bool,
) -> egui::Response {
    ui.add(ActionButton::new(icon, label).active(primary))
}

pub(super) fn dialog_tab(
    ui: &mut egui::Ui,
    icon: Glyph,
    label: &str,
    selected: bool,
) -> egui::Response {
    let label = crate::i18n::tr(label);
    let visual = ui.visuals();
    let text_ink = visual.text_color();
    let mut caption =
        ui.painter()
            .layout_no_wrap(label.into(), FontId::proportional(12.5), text_ink);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 33.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    let visual = ui.visuals();
    let accent = visual.selection.stroke.color;
    let (_, icon_ink) = crate::theme::selected_tool_colors(visual.panel_fill, accent, text_ink);
    let base = if selected {
        visual.selection.bg_fill
    } else {
        visual.window_fill()
    };
    let fill = if response.is_pointer_button_down_on() {
        base.lerp_to_gamma(accent, 0.18)
    } else if response.hovered() {
        base.lerp_to_gamma(accent, 0.1)
    } else {
        base
    };
    let edge = if response.has_focus() {
        visual.selection.stroke
    } else if selected {
        Stroke::new(1.0_f32, base.lerp_to_gamma(accent, 0.55))
    } else {
        visual.window_stroke
    };
    ui.painter()
        .rect(rect, 6, fill, edge, egui::StrokeKind::Inside);
    // Keep the tab label legible even if a translation leaves no room for the icon.
    let icon_width = if caption.size().x + 33. <= width {
        25.
    } else {
        0.
    };
    if caption.size().x > width - 8. {
        let size = crate::theme::caption_size(ui, label, 12.5, width - 8.);
        caption = ui
            .painter()
            .layout_no_wrap(label.into(), FontId::proportional(size), text_ink);
    }
    let start = rect.center().x - (caption.size().x + icon_width) * 0.5;
    if icon_width > 0. {
        let icon_rect =
            Rect::from_center_size(Pos2::new(start + 9., rect.center().y), Vec2::splat(18.));
        glyph(
            ui,
            icon_rect,
            icon,
            if selected { icon_ink } else { text_ink },
        );
    }
    let label_pos = Pos2::new(start + icon_width, rect.center().y - caption.size().y * 0.5);
    ui.painter()
        .with_clip_rect(rect)
        .galley(label_pos, caption, text_ink);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn setting_switch(ui: &mut egui::Ui, icon: Glyph, label: &str, enabled: &mut bool) {
    let label = crate::i18n::tr(label);
    let (rect, mut response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.), Sense::click());
    if response.clicked() {
        *enabled = !*enabled;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *enabled, label)
    });
    let visual = ui.visuals();
    let accent = visual.selection.stroke.color;
    let (tint, ink) =
        crate::theme::selected_tool_colors(visual.panel_fill, accent, visual.text_color());
    let focus = if response.has_focus() {
        visual.selection.stroke
    } else {
        Stroke::NONE
    };
    if response.hovered() || response.has_focus() {
        ui.painter()
            .rect(rect, 6, tint, focus, egui::StrokeKind::Inside);
    }
    glyph(
        ui,
        Rect::from_center_size(rect.left_center() + Vec2::new(12., 0.), Vec2::splat(18.)),
        icon,
        ink,
    );
    ui.painter().text(
        rect.left_center() + Vec2::new(28., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(crate::theme::caption_size(
            ui,
            label,
            13.,
            rect.width() - 70.,
        )),
        visual.text_color(),
    );
    let track = Rect::from_center_size(
        rect.right_center() - Vec2::new(18., 0.),
        Vec2::new(30., 17.),
    );
    let fill = if *enabled { ink } else { visual.window_fill() };
    let border = if *enabled {
        Stroke::NONE
    } else {
        visual.window_stroke
    };
    let thumb = if *enabled {
        visual.panel_fill
    } else {
        visual.weak_text_color()
    };
    ui.painter()
        .rect(track, 5, fill, border, egui::StrokeKind::Inside);
    let offset = if *enabled { 6.5 } else { -6.5 };
    ui.painter().rect_filled(
        Rect::from_center_size(track.center() + Vec2::new(offset, 0.), Vec2::splat(9.)),
        2,
        thumb,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
}

pub(crate) fn title(ui: &mut egui::Ui, icon: Glyph, title: &str, subtitle: Option<(&str, &str)>) {
    ui.horizontal(|ui| {
        let (badge, _) = ui.allocate_exact_size(Vec2::splat(34.), Sense::hover());
        ui.painter()
            .rect_filled(badge, 9, ui.visuals().selection.bg_fill);
        glyph(
            ui,
            badge.shrink(7.),
            icon,
            ui.visuals().selection.stroke.color,
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            ui.add(
                egui::Label::new(RichText::new(crate::i18n::tr(title)).size(16.).strong())
                    .truncate(),
            );
            if let Some((label, hint)) = subtitle {
                ui.add(egui::Label::new(RichText::new(label).size(11.5).weak()).truncate())
                    .on_hover_text(hint);
            }
        });
    });
}

/// Leave the drag gesture to the enclosing movable window or area.
pub(crate) fn drag_grip(ui: &mut egui::Ui) -> Rect {
    let (grip, _) = ui.allocate_exact_size(Vec2::new(12., 24.), Sense::hover());
    for x in [-2., 2.] {
        for y in [-5., 0., 5.] {
            ui.painter().circle_filled(
                grip.center() + Vec2::new(x, y),
                1.25,
                ui.visuals().weak_text_color(),
            );
        }
    }
    grip
}

pub(crate) fn drag_cursor(ui: &egui::Ui, header: Rect) {
    if ui.rect_contains_pointer(header) {
        ui.ctx()
            .set_cursor_icon(if ui.input(|i| i.pointer.primary_down()) {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
    }
}

/// A tab, paper insert and front pocket scaled together for lists and the grid.
pub(crate) fn folder_art(ui: &egui::Ui, rect: Rect) {
    let scale = rect.size().min_elem() / 32.;
    let layer = |x: f32, y: f32, w: f32, h: f32, radius: f32, color| {
        ui.painter().rect_filled(
            Rect::from_min_size(
                rect.center() + Vec2::new(x, y) * scale,
                Vec2::new(w, h) * scale,
            ),
            radius * scale,
            color,
        );
    };
    let (back, pocket) = if ui.visuals().dark_mode {
        (
            Color32::from_rgb(197, 118, 56),
            Color32::from_rgb(251, 193, 106),
        )
    } else {
        (
            Color32::from_rgb(201, 111, 41),
            Color32::from_rgb(245, 172, 72),
        )
    };
    layer(-14., -11., 13., 9., 3., back);
    layer(-14., -8., 28., 19., 3., back);
    layer(-11.5, -6., 23., 13., 2., Color32::from_rgb(255, 248, 224));
    layer(-14., -3.5, 28., 15., 3., pocket);
}

pub(super) fn browser_row(ui: &egui::Ui, rect: Rect, response: &egui::Response, selected: bool) {
    let visuals = ui.visuals();
    let accent = visuals.selection.stroke.color;
    let hovered = response.hovered() || response.is_pointer_button_down_on();
    if selected || hovered || response.has_focus() {
        let (fill, line) = crate::theme::photo_style(ui, response, selected, false);
        ui.painter()
            .rect(rect, 9, fill, line, egui::StrokeKind::Inside);
        if selected {
            ui.painter().rect_filled(
                Rect::from_center_size(rect.left_center() + Vec2::new(3., 0.), Vec2::new(3., 16.)),
                2,
                accent,
            );
        }
    }
}

pub(crate) fn collage_menu(response: &egui::Response) -> bool {
    let mut add = false;
    response.context_menu(|ui| {
        ui.set_min_width(165.);
        add =
            crate::chrome::menu_item(ui, crate::chrome::Icon::Collage, "Add to Collage", true, "");
    });
    add
}

pub(super) fn browser_action(ui: &mut egui::Ui, icon: Glyph, label: &str) -> egui::Response {
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        visuals.faint_bg_color = Color32::TRANSPARENT;
        if matches!(icon, Glyph::Star(true)) {
            let gold = if visuals.dark_mode {
                Color32::from_rgb(255, 200, 96)
            } else {
                Color32::from_rgb(177, 102, 14)
            };
            visuals.widgets.inactive.fg_stroke.color = gold;
            visuals.widgets.hovered.fg_stroke.color = gold;
        }
        action(ui, icon, label, None, false)
    })
    .inner
}

pub(crate) fn action(
    ui: &mut egui::Ui,
    icon: Glyph,
    label: &str,
    caption: Option<&str>,
    emphasized: bool,
) -> egui::Response {
    let label = crate::i18n::tr(label);
    let caption = caption.map(crate::i18n::tr);
    let width = caption.map_or(28., |text| {
        ui.painter()
            .layout_no_wrap(
                text.into(),
                FontId::proportional(11.5),
                ui.visuals().text_color(),
            )
            .size()
            .x
            + 31.
    });
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 28.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let visuals = ui.visuals();
    let interaction = ui.style().interact(&response);
    let ink = if emphasized {
        visuals.selection.stroke.color
    } else {
        interaction.fg_stroke.color
    };
    let fill = if response.hovered() || response.is_pointer_button_down_on() {
        interaction.weak_bg_fill
    } else if emphasized {
        visuals.selection.bg_fill
    } else {
        visuals.faint_bg_color
    };
    ui.painter().rect(
        rect,
        6,
        fill,
        if response.has_focus() {
            visuals.selection.stroke
        } else {
            interaction.bg_stroke
        },
        egui::StrokeKind::Inside,
    );
    if let Some(caption) = caption {
        let center = rect.left_center() + Vec2::new(13., 0.);
        glyph(
            ui,
            Rect::from_center_size(center, Vec2::splat(15.)),
            icon,
            ink,
        );
        ui.painter().text(
            rect.left_center() + Vec2::new(24., 0.),
            Align2::LEFT_CENTER,
            caption,
            FontId::proportional(11.5),
            ink,
        );
    } else {
        glyph(ui, rect.shrink(6.), icon, ink);
    }
    response
        .on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn clipped_text(ui: &egui::Ui, rect: Rect, text: &str, size: f32, ink: Color32) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), ink);
    job.wrap.max_width = rect.width().max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let text = ui.painter().layout_job(job);
    let pos = Pos2::new(rect.left(), rect.center().y - text.size().y * 0.5);
    ui.painter().with_clip_rect(rect).galley(pos, text, ink);
}

pub(super) fn stat(ui: &mut egui::Ui, label: &str, value: &str) {
    let label = crate::i18n::tr(label);
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(7)
        .inner_margin(egui::Margin::symmetric(8, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.;
            ui.label(RichText::new(label).size(11.).weak());
            ui.add(egui::Label::new(RichText::new(value).size(13.).strong()).wrap());
        });
}

pub(super) fn detail(ui: &mut egui::Ui, label: &str, value: &str) {
    let label = crate::i18n::tr(label);
    ui.horizontal_top(|ui| {
        let width = (ui.available_width() * 0.35).clamp(49., 94.);
        ui.add_sized(
            [width, 15.],
            egui::Label::new(RichText::new(label).size(11.5).weak()).wrap(),
        );
        ui.add(
            egui::Label::new(RichText::new(value).size(12.))
                .wrap()
                .selectable(true),
        );
    });
}
