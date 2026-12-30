//! Stream one composited frame ahead. Seeking never queues another decoder
//! or caches a whole animation in memory.
use super::{ActionButton, Decoded, Glyph, Loaded, Viewer, decode, egui, load_texture};
use crate::i18n::tr;
use std::{
    ops::RangeInclusive,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::Duration,
};
enum Event {
    Frame(Box<Frame>),
    End(u64),
    Error(String),
}
struct Frame {
    loaded: Loaded,
    delay: Duration,
    index: usize,
    total: usize,
    generation: u64,
}
pub(super) struct Player {
    frames: mpsc::Receiver<Event>,
    seek: mpsc::Sender<(usize, u64)>,
    generation: u64,
    pending: Option<Frame>,
    shown_at: f64,
    pub(super) paused: bool,
    index: usize,
    total: usize,
    speed: f64,
    scrubbing: Option<usize>,
    range: Option<RangeInclusive<usize>>,
    seeking: bool,
    ended: bool,
}

impl Player {
    pub(super) fn start(
        ctx: &egui::Context,
        path: &Path,
        format: &str,
        max_side: u32,
    ) -> Option<Self> {
        if !matches!(format, "GIF" | "WebP" | "APNG") {
            return None;
        }
        let path = path.to_owned();
        let repaint = ctx.clone();
        let format = format.to_owned();
        let (tx, frames) = mpsc::sync_channel(1);
        let (seek, requests) = mpsc::channel::<(usize, u64)>();
        std::thread::spawn(move || {
            let mut request = None;
            loop {
                let (mut target, generation) = request.take().unwrap_or((1, 0));
                let mut multiple = false;
                let mut disconnected = false;
                let result = decode::animation::play(
                    &path,
                    &format,
                    false,
                    |index, total, pixels, delay| {
                        if let Some(next) = requests.try_iter().last() {
                            request = Some(next);
                            return false;
                        }
                        if generation == 0 && delay.is_zero() {
                            return true;
                        }
                        if total > 0 && target > total {
                            return false;
                        }
                        if index < target {
                            return true;
                        }
                        multiple = true;
                        target = 1;
                        let loaded = Loaded::new(
                            Arc::new(Decoded {
                                pixels,
                                format: format.clone(),
                            }),
                            max_side,
                        );
                        disconnected = tx
                            .send(Event::Frame(Box::new(Frame {
                                loaded,
                                delay,
                                index,
                                total,
                                generation,
                            })))
                            .is_err();
                        repaint.request_repaint();
                        !disconnected
                    },
                );
                if disconnected {
                    break;
                }
                if let Err(error) = result {
                    let _ = tx.send(Event::Error(error));
                    break;
                }
                if request.is_some() {
                    continue;
                }
                if !multiple {
                    break;
                }
                // Finite playback has ended. Keep the last frame inspectable.
                if tx.send(Event::End(generation)).is_err() {
                    break;
                }
                repaint.request_repaint();
                let Ok(next) = requests.recv() else { break };
                request = Some(next);
            }
            drop(tx);
            repaint.request_repaint();
        });
        Some(Self {
            frames,
            seek,
            generation: 0,
            pending: None,
            shown_at: ctx.input(|i| i.time),
            paused: false,
            index: 1,
            total: 0,
            speed: 1.,
            scrubbing: None,
            range: None,
            seeking: false,
            ended: false,
        })
    }
    fn jump(&mut self, index: usize) {
        self.generation = self.generation.wrapping_add(1);
        self.pending = None;
        self.paused = true;
        self.ended = false;
        self.seeking = true;
        let _ = self
            .seek
            .send((index.clamp(1, self.total.max(1)), self.generation));
    }
    fn toggle(&mut self) {
        if self.ended {
            self.jump(1)
        }
        self.paused = !self.paused
    }

    fn controls(&mut self, ui: &mut egui::Ui) -> Option<RangeInclusive<usize>> {
        let mut export = None;
        let mut seek = None;
        ui.spacing_mut().item_spacing.x = 4.;
        ui.horizontal_wrapped(|ui| {
            let button = |ui: &mut egui::Ui, g, label| {
                ui.add(ActionButton::new(g, label).compact(true)).clicked()
            };
            if button(ui, Glyph::Previous, "Previous frame") {
                seek = Some(if self.index <= 1 {
                    self.total
                } else {
                    self.index - 1
                })
            }
            let (icon, action) = if self.paused {
                (Glyph::Play, "Play Animation")
            } else {
                (Glyph::Pause, "Pause Animation")
            };
            if button(ui, icon, action) {
                self.toggle()
            }
            if button(ui, Glyph::Next, "Next frame") {
                seek = Some(self.index % self.total + 1)
            }
            let mut value = self.scrubbing.unwrap_or(self.index);
            ui.spacing_mut().slider_width = (ui.available_width() - 233.).clamp(72., 160.);
            let timeline = ui.add(egui::Slider::new(&mut value, 1..=self.total).show_value(false));
            if timeline.changed() {
                self.paused = true;
                self.scrubbing = Some(value)
            }
            if !timeline.dragged() {
                seek = seek.or(self.scrubbing.take())
            }
            ui.label(format!("{value} / {}", self.total));
            egui::ComboBox::from_id_salt("animation-speed")
                .width(63.)
                .selected_text(format!("{}×", self.speed))
                .show_ui(ui, |ui| {
                    for speed in [0.25, 0.5, 1., 1.5, 2., 4.] {
                        ui.selectable_value(&mut self.speed, speed, format!("{speed}×"));
                    }
                });
            if button(ui, Glyph::Export, "Export frames…") {
                self.paused = true;
                self.range = if self.range.is_some() {
                    None
                } else {
                    Some(self.index..=self.index)
                };
            }
        });
        if let Some(n) = seek {
            self.jump(n)
        }
        if let Some(range) = &mut self.range {
            ui.horizontal_wrapped(|ui| {
                let (mut a, mut b) = (*range.start(), *range.end());
                ui.add(egui::DragValue::new(&mut a).range(1..=self.total));
                ui.label("–");
                ui.add(egui::DragValue::new(&mut b).range(a..=self.total));
                if ui.button(tr("Current")).clicked() {
                    a = self.index;
                    b = a;
                }
                if ui.button(tr("All")).clicked() {
                    a = 1;
                    b = self.total;
                }
                *range = a..=b.max(a);
                if ui.add(ActionButton::new(Glyph::Save, "PNG…")).clicked() {
                    export = Some(range.clone())
                }
            });
        }
        export
    }
}

impl Viewer {
    pub(super) fn toggle_animation(&mut self) {
        if !self.has_pixel_edits()
            && let Some(player) = &mut self.animation
        {
            player.toggle()
        }
    }
    fn animation_busy(&self) -> bool {
        self.tools.grid.is_some()
            || self.image_dialog_open()
            || self.settings_open
            || self.editing_image
            || self.saving_image
            || self.has_pixel_edits()
    }
    pub(super) fn animation_controls(&mut self, ctx: &egui::Context, stage: egui::Rect) {
        if self.animation.is_none() || self.animation_busy() || self.slideshow.is_some() {
            return;
        }
        let player = self.animation.as_mut().unwrap();
        if player.total < 2 || stage.width() < 235. || stage.height() < 130. {
            return;
        }
        let mut export = None;
        egui::Area::new("animation-controls".into())
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(stage.center_top() + egui::vec2(0., 8.))
            .constrain_to(stage)
            .show(ctx, |ui| {
                crate::theme::floating(ctx).inner_margin(6).show(ui, |ui| {
                    ui.set_max_width((stage.width() - 40.).clamp(208., 490.));
                    export = player.controls(ui)
                });
            });
        if let (Some(range), Some(path), Some((pic, _))) = (export, &self.file, &self.picture) {
            self.pick(super::PickKind::FrameFolder(Extraction {
                range,
                path: path.clone(),
                format: pic.format.clone(),
            }))
        }
    }
    pub(super) fn tick_animation(&mut self, ctx: &egui::Context) {
        if self.animation.is_none() {
            return;
        }
        let wait = self.animation_busy()
            || egui::Popup::is_any_open(ctx)
            || self.slideshow.as_ref().is_some_and(|show| show.paused);
        let player = self.animation.as_mut().unwrap();
        let now = ctx.input(|i| i.time);
        if player.pending.is_none() {
            loop {
                match player.frames.try_recv() {
                    Ok(Event::Frame(next)) if next.generation != player.generation => continue,
                    Ok(Event::Frame(next)) => {
                        player.total = next.total;
                        player.pending = Some(*next);
                        break;
                    }
                    Ok(Event::End(generation)) if generation != player.generation => continue,
                    Ok(Event::End(_)) => {
                        player.paused = true;
                        player.ended = true;
                        return;
                    }
                    Ok(Event::Error(e)) => {
                        self.animation = None;
                        self.report(Err(e));
                        return;
                    }
                    Err(mpsc::TryRecvError::Empty) => return,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.animation = None;
                        return;
                    }
                }
            }
        }
        if wait || player.paused && !player.seeking {
            player.shown_at = now;
            return;
        }
        let due =
            player.shown_at + player.pending.as_ref().unwrap().delay.as_secs_f64() / player.speed;
        if now < due && !player.seeking {
            ctx.request_repaint_after(Duration::from_secs_f64(due - now));
            return;
        }
        let frame = player.pending.take().unwrap();
        player.index = frame.index;
        player.seeking = false;
        player.shown_at = now;
        let frame = frame.loaded;
        let texture = load_texture(
            ctx,
            "Animation",
            frame.preview.as_ref().unwrap_or(&frame.image.pixels),
        );
        self.tools.original = Some(texture.clone());
        self.original = Some(frame.image.clone());
        self.picture = Some((frame.image, texture));
        ctx.request_repaint();
    }
}
pub(super) struct Extraction {
    path: PathBuf,
    format: String,
    range: RangeInclusive<usize>,
}
impl Extraction {
    pub(super) fn start(self, viewer: &Viewer, ctx: &egui::Context, folder: PathBuf) {
        let post = super::post(viewer.sender.clone(), ctx.clone());
        std::thread::spawn(move || post(super::Reply::Sent(self.save(&folder))));
    }
    fn save(&self, folder: &Path) -> Result<String, String> {
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let mut error = None;
        let mut saved = 0;
        decode::animation::play(&self.path, &self.format, true, |index, _, image, _| {
            if self.range.contains(&index) {
                let base = format!("{stem}-{index:04}");
                let dest = (1..=1000)
                    .map(|n| {
                        folder.join(if n == 1 {
                            format!("{base}.png")
                        } else {
                            format!("{base}-{n}.png")
                        })
                    })
                    .find(|p| !p.try_exists().unwrap_or(true));
                let result = dest
                    .ok_or_else(|| tr("Choose destination folder").to_string())
                    .and_then(|p| super::output::save_crop_png(&p, &image));
                if let Err(e) = result {
                    error = Some(e);
                    return false;
                }
                saved += 1;
            }
            index < *self.range.end()
        })?;
        let expected = self.range.end() - self.range.start() + 1;
        if saved != expected {
            return Err(format!(
                "{saved} / {expected} PNG · {}",
                error.unwrap_or_else(|| tr("Frames").to_string())
            ));
        }
        Ok(format!("{saved} PNG · {}", folder.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Frame, Rgba, RgbaImage, codecs::gif::GifEncoder};
    fn sample() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Dawn.gif");
        let mut encoder = GifEncoder::new(std::fs::File::create(&file).unwrap());
        for n in [20, 60, 95] {
            encoder
                .encode_frame(Frame::new(RgbaImage::from_pixel(
                    3,
                    2,
                    Rgba([n, 0, 0, 255]),
                )))
                .unwrap();
        }
        (dir, file)
    }
    #[test]
    fn export_frame_ranges_use_composited_pixels_and_never_overwrite() {
        let (dir, path) = sample();
        let folder = dir.path();
        let original = folder.join("Dawn-0002.png");
        std::fs::write(&original, b"existing").unwrap();
        let mut job = Extraction {
            path,
            format: "GIF".into(),
            range: 2..=3,
        };
        job.save(folder).unwrap();
        assert!(!folder.join("Dawn-0001.png").exists());
        assert_eq!(std::fs::read(&original).unwrap(), b"existing");
        assert_eq!(
            image::open(folder.join("Dawn-0002-2.png"))
                .unwrap()
                .to_rgba8()[(0, 0)][0],
            60
        );
        job.range = 1..=3;
        job.save(folder).unwrap();
        assert_eq!(
            image::open(folder.join("Dawn-0001.png"))
                .unwrap()
                .to_rgba8()[(0, 0)][0],
            20
        );
    }
    #[test]
    fn seek_replaces_buffered_frames_and_controls_fit_small_windows() {
        let (_dir, path) = sample();
        let ctx = egui::Context::default();
        let mut p = Player::start(&ctx, &path, "GIF", 1024).unwrap();
        let Event::Frame(f) = p.frames.recv_timeout(Duration::from_secs(4)).unwrap() else {
            panic!()
        };
        assert_eq!((f.index, f.total), (2, 3));
        p.total = f.total;
        p.jump(3);
        p.jump(1);
        loop {
            if let Event::Frame(f) = p.frames.recv_timeout(Duration::from_secs(4)).unwrap()
                && f.generation == p.generation
            {
                assert_eq!(f.index, 1);
                assert_eq!(f.loaded.image.pixels[(0, 0)][0], 20);
                break;
            }
        }
        assert!(p.paused);
        p.range = Some(1..=3);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(384., 370.));
        for &lang in crate::i18n::Language::ALL {
            lang.activate();
            for dark in [false, true] {
                ctx.set_visuals(if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
                ctx.data_mut(|d| d.insert_temp("touch-ui".into(), dark));
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            p.controls(ui);
                            assert!(
                                screen.contains_rect(ui.min_rect()),
                                "{lang:?} {:?}",
                                ui.min_rect()
                            );
                        });
                    },
                );
            }
        }
    }
}
