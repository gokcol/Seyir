use super::{Decoded, Loaded, Viewer, decode, egui, load_texture};
use std::{
    path::Path,
    sync::{Arc, mpsc},
    time::Duration,
};

pub(super) struct Player {
    frames: mpsc::Receiver<(Loaded, Duration)>,
    pending: Option<(Loaded, Duration)>,
    shown_at: f64,
    pub(super) paused: bool,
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
        std::thread::spawn(move || {
            let result = decode::animation::stream(&path, &format, |pixels, delay| {
                let frame = Loaded::new(
                    Arc::new(Decoded {
                        pixels,
                        format: format.clone(),
                    }),
                    max_side,
                );
                if tx.send((frame, delay)).is_err() {
                    return false;
                }
                repaint.request_repaint();
                true
            });
            if let Err(error) = result {
                eprintln!("Animation stopped: {error}");
            }
            drop(tx);
            repaint.request_repaint();
        });
        Some(Self {
            frames,
            pending: None,
            shown_at: ctx.input(|i| i.time),
            paused: false,
        })
    }
}

impl Viewer {
    pub(super) fn toggle_animation(&mut self) {
        if !self.has_pixel_edits()
            && let Some(player) = &mut self.animation
        {
            player.paused = !player.paused;
        }
    }

    pub(super) fn tick_animation(&mut self, ctx: &egui::Context) {
        if self.animation.is_none() {
            return;
        }
        let wait = self.tools.grid.is_some()
            || self.image_dialog_open()
            || self.settings_open
            || self.editing_image
            || self.saving_image
            || self.has_pixel_edits()
            || egui::Popup::is_any_open(ctx)
            || self.slideshow.as_ref().is_some_and(|show| show.paused);
        let player = self.animation.as_mut().unwrap();
        let now = ctx.input(|i| i.time);
        if player.pending.is_none() {
            match player.frames.try_recv() {
                Ok(next) => player.pending = Some(next),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.animation = None;
                    return;
                }
            }
        }
        if wait || player.paused {
            player.shown_at = now;
            return;
        }
        let due = player.shown_at + player.pending.as_ref().unwrap().1.as_secs_f64();
        if now < due {
            ctx.request_repaint_after(Duration::from_secs_f64(due - now));
            return;
        }
        let (frame, _) = player.pending.take().unwrap();
        player.shown_at = now;
        // Each frame has its own texture so a pinned comparison or edit stays still.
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
