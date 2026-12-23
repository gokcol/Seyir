//! Debounce image encoding and stop obsolete limit searches between candidates.
use super::{ExportImage, Size, output};
use crate::{i18n::tr, work::Latest};
use eframe::egui;
use std::{
    sync::{Arc, Weak, mpsc},
    time::{Duration, Instant},
};

fn file_size(bytes: u64) -> String {
    match bytes {
        1..=99 => "<0.1 KB".into(),
        0 | 100..=999_949 => format!("{:.1} KB", bytes as f64 / 1_000.),
        _ => format!("{:.2} MB", bytes as f64 / 1_000_000.),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Request {
    Pixels(Size),
    LimitBytes(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Original {
    Reading,
    Disk(u64),
    Encoded(u64),
    Unavailable,
}

enum Measurement {
    Original(Original),
    Estimate(Request, Result<(Size, u64), String>),
}

pub(super) struct FileSizes {
    worker: Latest<Option<(Request, Weak<()>)>>,
    results: mpsc::Receiver<Measurement>,
    active: Arc<()>,
    format: output::Format,
    original: Original,
    estimate: Option<Result<(Size, u64), String>>,
    requested: Option<Request>,
    due: Option<Instant>,
}

impl FileSizes {
    pub(super) fn new(ctx: &egui::Context, image: &ExportImage) -> Self {
        let ctx = ctx.clone();
        let (send, results) = mpsc::channel();
        let source = image.source.clone();
        let angle = image.angle;
        let format = output::Format::from_path(&image.path).unwrap_or(output::Format::Png);
        let mut path = Some(image.path.clone());
        let worker = Latest::start(move |job: Option<(Request, Weak<()>)>| {
            if let Some(path) = path.take() {
                let original = match crate::archive::byte_len(&path) {
                    Some(n) if n > 0 => Original::Disk(n),
                    // Clipboard images have no on-disk size. Measure the same
                    // full-size encoding that the file-size search will use.
                    _ => {
                        let bytes = if angle == 0. {
                            output::encoded_len(&source.pixels, format)
                        } else {
                            output::render(&source.pixels, angle, Size::Original)
                                .and_then(|pixels| output::encoded_len(&pixels, format))
                        };
                        bytes.map_or(Original::Unavailable, Original::Encoded)
                    }
                };
                if send.send(Measurement::Original(original)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            let Some((request, active)) = job else { return };
            let cancelled = || active.strong_count() == 0;
            if cancelled() {
                return;
            }
            let result = match request {
                Request::Pixels(size) => output::render(&source.pixels, angle, size)
                    .and_then(|image| output::encoded_len(&image, format))
                    .map(|bytes| (size, bytes)),
                Request::LimitBytes(bytes) => output::fit_file_size(
                    &source.pixels,
                    angle,
                    format,
                    u64::from(bytes),
                    cancelled,
                ),
            };
            if !cancelled() && send.send(Measurement::Estimate(request, result)).is_ok() {
                ctx.request_repaint();
            }
        });
        worker.submit(None);
        Self {
            worker,
            results,
            active: Arc::new(()),
            format,
            original: Original::Reading,
            estimate: None,
            requested: None,
            due: None,
        }
    }

    pub(super) fn poll(&mut self) {
        for measurement in self.results.try_iter() {
            match measurement {
                Measurement::Original(value) => self.original = value,
                Measurement::Estimate(key, value) if Some(key) == self.requested => {
                    self.estimate = Some(value);
                    self.due = None;
                }
                _ => {}
            }
        }
    }

    pub(super) fn update(&mut self, ctx: &egui::Context, request: Option<Request>) {
        if self.requested != request {
            self.active = Arc::new(());
            self.requested = request;
            self.estimate = None;
            self.due = request.map(|_| Instant::now() + Duration::from_millis(220));
        }
        if let Some(due) = self.due {
            if let Some(delay) = due.checked_duration_since(Instant::now()) {
                ctx.request_repaint_after(delay);
            } else {
                self.worker
                    .submit(request.map(|key| (key, Arc::downgrade(&self.active))));
                self.due = None;
            }
        }
    }

    pub(super) fn format(&self) -> &'static str {
        match self.format {
            output::Format::Jpeg => "JPEG",
            output::Format::Png => "PNG",
            output::Format::WebP => "WebP",
        }
    }

    pub(super) fn original_label(&self) -> String {
        match self.original {
            Original::Disk(bytes) => format!("{} · {}", tr("On disk"), file_size(bytes)),
            Original::Encoded(bytes) => format!("≈ {} · {}", file_size(bytes), self.format()),
            Original::Reading => tr("Estimating…").into(),
            Original::Unavailable => tr("Estimate unavailable").into(),
        }
    }

    pub(super) fn original_bytes(&self) -> Option<u32> {
        match self.original {
            Original::Disk(n) | Original::Encoded(n) => {
                Some(n.clamp(1, u64::from(u32::MAX)) as u32)
            }
            _ => None,
        }
    }

    pub(super) fn fitted(&self) -> Option<Size> {
        self.estimate.as_ref()?.as_ref().ok().map(|&(size, _)| size)
    }

    /// Give the thumbnail immediate feedback during a drag. This rough area
    /// estimate never supplies the displayed pixel count or enables Apply.
    pub(super) fn pending_footprint(&self, current: (u32, u32)) -> Option<(u32, u32)> {
        let Some(Request::LimitBytes(bytes)) = self.requested else {
            return None;
        };
        if self.estimate.is_some() {
            return None;
        }
        let scale = (f64::from(bytes) / f64::from(self.original_bytes()?))
            .sqrt()
            .min(1.);
        let side = |n| (f64::from(n) * scale).round().max(1.) as u32;
        Some((side(current.0), side(current.1)))
    }

    pub(super) fn proposed(&self) -> String {
        match &self.estimate {
            Some(Ok((_, bytes))) => format!("≈ {} · {}", file_size(*bytes), self.format()),
            Some(Err(message)) if message == "Increase the target size." => tr(message).into(),
            Some(Err(_)) => tr("Estimate unavailable").into(),
            None if self.requested.is_some() => tr("Estimating…").into(),
            None => tr("No change").into(),
        }
    }

    pub(super) fn difference(&self) -> Option<String> {
        let disk = u64::from(self.original_bytes()?);
        let &(_, bytes) = self.estimate.as_ref()?.as_ref().ok()?;
        let sign = if bytes < disk { "−" } else { "+" };
        (bytes != disk).then(|| format!("{sign}{}", file_size(disk.abs_diff(bytes))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;

    #[test]
    fn file_sizes_use_decimal_kb_and_mb() {
        assert_eq!(file_size(65), "<0.1 KB");
        assert_eq!(file_size(126_400), "126.4 KB");
        assert_eq!(file_size(1_000_000), "1.00 MB");
        assert_eq!(file_size(4_230_000), "4.23 MB");
    }

    #[test]
    fn resize_clipboard_limit_uses_the_full_size_encoding_even_below_one_kb() {
        let ctx = egui::Context::default();
        let source = Arc::new(crate::decode::Decoded {
            pixels: RgbaImage::new(8, 5),
            format: "PNG".into(),
        });
        for angle in [0., 90.] {
            let image = ExportImage {
                path: Default::default(),
                source: source.clone(),
                original: source.clone(),
                angle,
            };
            let mut sizes = FileSizes::new(&ctx, &image);
            let start = Instant::now();
            while sizes.original == Original::Reading {
                sizes.poll();
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(1));
            }
            let pixels = output::render(&source.pixels, angle, Size::Original).unwrap();
            let bytes = output::encoded_len(&pixels, output::Format::Png).unwrap();
            assert!(bytes < 1000);
            assert_eq!(sizes.original, Original::Encoded(bytes));
            assert_eq!(sizes.original_bytes(), Some(bytes as u32));
            assert!(sizes.original_label().ends_with("PNG"));
        }
    }

    #[test]
    fn resize_estimates_match_exports_and_drop_outdated_results() {
        let ctx = egui::Context::default();
        let temp = tempfile::tempdir().unwrap();
        let sample = RgbaImage::from_fn(120, 60, |x, y| {
            image::Rgba([x as u8, y as u8, (x * y) as u8, 200])
        });
        for (ext, label) in [
            ("jpg", "JPEG"),
            ("png", "PNG"),
            ("webp", "WebP"),
            ("bmp", "PNG"),
        ] {
            let path = temp.path().join(format!("photo.{ext}"));
            if ext == "bmp" {
                sample.save(&path).unwrap();
            } else {
                output::save_as(&path, &sample, 0., Size::Original, false).unwrap();
            }
            let source = Arc::new(crate::decode::decode(&path).unwrap());
            let original = std::fs::read(&path).unwrap();
            let image = ExportImage {
                path,
                source: source.clone(),
                original: source.clone(),
                angle: 90.,
            };
            let mut sizes = FileSizes::new(&ctx, &image);
            let size = Size::Percent(50);
            let dest = temp.path().join(format!(
                "export-{ext}.{}",
                if ext == "bmp" { "png" } else { ext }
            ));
            output::save_as(&dest, &source.pixels, image.angle, size, false).unwrap();
            let bytes = dest.metadata().unwrap().len();
            let pixels = output::render(&source.pixels, image.angle, size).unwrap();
            assert_eq!(
                output::encoded_len(&pixels, output::Format::from_path(&dest).unwrap()).unwrap(),
                bytes
            );

            sizes.update(&ctx, Some(Request::Pixels(size)));
            sizes.due = Some(Instant::now());
            let start = Instant::now();
            while sizes.proposed() == "Estimating…" {
                sizes.poll();
                sizes.update(&ctx, Some(Request::Pixels(size)));
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(sizes.original, Original::Disk(original.len() as u64));
            assert_eq!(
                sizes.proposed(),
                format!("≈ {} · {label}", file_size(bytes))
            );
            assert_eq!(std::fs::read(&image.path).unwrap(), original);

            let (sender, receiver) = mpsc::channel();
            sizes.results = receiver;
            sender
                .send(Measurement::Estimate(Request::Pixels(size), Ok((size, 42))))
                .unwrap();
            sizes.update(&ctx, Some(Request::Pixels(Size::Percent(25))));
            sizes.poll();
            assert_eq!(sizes.proposed(), "Estimating…");
            sizes.update(&ctx, Some(Request::LimitBytes(1_000)));
            sizes.original = Original::Disk(4_000);
            assert_eq!(sizes.pending_footprint((60, 120)), Some((30, 60)));
            assert_eq!(sizes.fitted(), None);
            sizes.update(&ctx, None);
            assert_eq!(sizes.pending_footprint((60, 120)), None);
            assert_eq!(sizes.proposed(), "No change");
        }
    }
}
