//! Preview-only focus peaking. Work on a bounded proxy, never on the output buffer.
use super::*;

fn edges(source: &RgbaImage) -> RgbaImage {
    let (w, h) = source.dimensions();
    let mut out = RgbaImage::new(w, h);
    let luma = |x, y| {
        let [r, g, b, a] = source[(x, y)].0;
        (i32::from(r) * 54 + i32::from(g) * 183 + i32::from(b) * 19) * i32::from(a) / 65280
    };
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let center = luma(x, y);
            let dx = (2 * center - luma(x - 1, y) - luma(x + 1, y)).abs();
            let dy = (2 * center - luma(x, y - 1) - luma(x, y + 1)).abs();
            let alpha = ((dx.max(dy) - 25) * 4).clamp(0, 220) as u8;
            if alpha > 0 && source[(x, y)][3] > 0 {
                out[(x, y)] = image::Rgba([255, 59, 103, alpha]);
            }
        }
    }
    out
}
type Key = std::sync::Weak<Decoded>;
pub(super) struct Peaking {
    work: Latest<Arc<Decoded>>,
    replies: mpsc::Receiver<(Key, RgbaImage)>,
    current: Key,
    texture: Option<egui::TextureHandle>,
}
impl Peaking {
    pub(super) fn new(ctx: &egui::Context) -> Self {
        let (tx, replies) = mpsc::channel();
        let ctx = ctx.clone();
        let work = Latest::start(move |image: Arc<Decoded>| {
            let source = &image.pixels;
            let mask = if source.width().max(source.height()) > 1400 {
                edges(&scaled(source, 1400))
            } else {
                edges(source)
            };
            let _ = tx.send((Arc::downgrade(&image), mask));
            ctx.request_repaint();
        });
        Self {
            work,
            replies,
            current: Key::new(),
            texture: None,
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &egui::Ui,
        canvas: &Canvas,
        view: egui::Rect,
        image: &Arc<Decoded>,
    ) {
        let key = Arc::downgrade(image);
        if !self.current.ptr_eq(&key) {
            self.texture = None;
            self.current = key;
            self.work.submit(image.clone());
        }
        while let Ok((key, mask)) = self.replies.try_recv() {
            if self.current.ptr_eq(&key) {
                self.texture = Some(load_texture(ui.ctx(), "focus peaking", &mask));
            }
        }
        if let Some(tex) = &self.texture {
            canvas.paint_region(
                ui,
                tex.id(),
                [image.pixels.width(), image.pixels.height()],
                view,
                view,
            );
        }
        super::view_tools::pill(
            ui,
            view.center_top() + egui::vec2(0., 28.),
            &format!("{}  ·  H", tr("Focus check")),
            1.,
        );
    }
}

#[test]
fn peaking_is_transparent_on_flat_or_invisible_areas() {
    let source = RgbaImage::from_fn(40, 20, |x, y| {
        let v = if x < 20 { 20 } else { 230 };
        image::Rgba([v, v, v, if y < 10 { 255 } else { 0 }])
    });
    let mask = edges(&source);
    assert!(mask[(19, 5)][3] > 0);
    assert_eq!(mask[(10, 5)][3], 0);
    assert_eq!(mask[(19, 15)][3], 0);
    assert_eq!(edges(&RgbaImage::new(1, 1)).dimensions(), (1, 1));
}
