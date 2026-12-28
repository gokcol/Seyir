//! Keep explicitly targeted frames stable while a collage is being filled.
use super::*;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

impl Plan {
    pub(super) fn clear_gaps(&mut self) {
        self.empty_frames.clear();
        self.vacant.clear();
    }
    pub(super) fn frame_count(&self) -> usize {
        if self.photos.is_empty() && self.empty_frames.is_empty() {
            DEFAULT_COUNT
        } else {
            self.photos.len() + self.empty_frames.len()
        }
    }

    pub(super) fn photo_index(&self, frame: usize) -> Option<usize> {
        let before = self.empty_frames.binary_search(&frame).err()?;
        let index = frame - before;
        (index < self.photos.len()).then_some(index)
    }

    pub(super) fn frame_of(&self, index: usize) -> usize {
        let mut slot = index;
        for &gap in &self.empty_frames {
            if gap > slot {
                break;
            }
            slot += 1;
        }
        slot
    }

    pub(super) fn choose_template(&mut self, template: Template) {
        if template == Template::Custom && self.custom_count() != self.frame_count() {
            self.clear_gaps();
        }
        self.template = template;
    }

    fn reserve_frames(&mut self) {
        let count = if self.template == Template::Custom {
            self.custom_count()
        } else {
            self.frame_count()
        };
        let tracked = self.photos.len() + self.empty_frames.len();
        self.empty_frames.extend(tracked..count);
    }

    pub(super) fn add_at(&mut self, paths: Vec<PathBuf>, target: Option<usize>) -> bool {
        let mut next = target.unwrap_or(0);
        let mut reserve = target.is_some();
        for path in paths {
            if self.photos.iter().any(|p| p.path == path) {
                continue;
            }
            if self.photos.len() == self.limit() {
                return false;
            }
            if reserve {
                self.reserve_frames();
                reserve = false;
            }
            if self.empty_frames.is_empty() {
                self.photos.push(Photo::new(path));
            } else {
                // Fill in reading order from the drop, wrapping before growing.
                let gap = self.empty_frames.partition_point(|&slot| slot < next)
                    % self.empty_frames.len();
                let slot = self.empty_frames.remove(gap);
                let mut photo = Photo::new(path);
                if let Some(framing) = self.vacant.remove(&slot) {
                    framing.apply(&mut photo);
                }
                self.photos.insert(slot - gap, photo);
                next = slot + 1;
            }
        }
        true
    }

    pub(super) fn vacate(&mut self, index: usize) -> Photo {
        self.reserve_frames();
        let frame = self.frame_of(index);
        self.empty_frames.insert(frame - index, frame);
        self.photos.remove(index)
    }

    pub(super) fn move_to_empty(&mut self, index: usize, target: usize) -> usize {
        self.reserve_frames();
        if self.empty_frames.binary_search(&target).is_err() {
            return index;
        }
        let photo = self.vacate(index);
        let gap = self.empty_frames.partition_point(|&slot| slot < target);
        self.empty_frames.remove(gap);
        self.vacant.remove(&target);
        self.photos.insert(target - gap, photo);
        target - gap
    }
}

impl Editor {
    pub(super) fn place_photos(&mut self, paths: Vec<PathBuf>, target: Option<usize>) {
        let count = self.plan.photos.len();
        let selected = self.plan.photos.get(self.selected).map(|p| p.path.clone());
        let all = self.plan.add_at(paths, target);
        if count != self.plan.photos.len() {
            let index = target
                .and_then(|frame| self.plan.photo_index(frame))
                .or_else(|| {
                    let selected = selected?;
                    self.plan.photos.iter().position(|p| p.path == selected)
                });
            self.select_one(index.unwrap_or(0));
            self.message = (!all).then(|| Err(self.plan.overflow()));
        } else if !all {
            self.message = Some(Err(self.plan.overflow()));
        }
    }

    pub(super) fn drop_photos(&mut self, frame: usize, mut paths: Vec<PathBuf>) {
        paths.retain(|p| super::super::image_input(p));
        if paths.is_empty() {
            return;
        }
        if paths.len() == 1
            && let Some(index) = self.plan.photo_index(frame)
        {
            self.select_one(index);
            self.substitute(paths.remove(0));
        } else {
            self.place_photos(paths, Some(frame));
        }
    }

    // Native file drags can stop delivering ordinary pointer motion. Read the
    // actual client position only for the duration of the drag.
    pub(in crate::viewer) fn track_file_drag(
        &mut self,
        ctx: &egui::Context,
        frame: &eframe::Frame,
    ) {
        self.drop_point = None;
        let (hover, drop) = ctx.input(|i| {
            (
                !i.raw.hovered_files.is_empty(),
                !i.raw.dropped_files.is_empty(),
            )
        });
        if hover {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        if hover || drop {
            self.drop_point = native_point(ctx, frame);
        }
    }
}

#[cfg(target_os = "macos")]
fn native_point(ctx: &egui::Context, frame: &eframe::Frame) -> Option<egui::Pos2> {
    let handle = frame.window_handle().ok()?;
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return None;
    };
    // SAFETY: eframe's borrowed AppKit handle provides the live NSView on
    // the main thread. No reference escapes this call.
    let view = unsafe { raw.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
    let p = view.convertPoint_fromView(view.window()?.mouseLocationOutsideOfEventStream(), None);
    let bounds = view.bounds();
    let y = p.y - bounds.origin.y;
    let y = if view.isFlipped() {
        y
    } else {
        bounds.size.height - y
    };
    Some(egui::pos2((p.x - bounds.origin.x) as f32, y as f32) / ctx.zoom_factor())
}

#[cfg(windows)]
fn native_point(ctx: &egui::Context, frame: &eframe::Frame) -> Option<egui::Pos2> {
    use windows::Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::ScreenToClient,
        UI::WindowsAndMessaging::GetCursorPos,
    };
    let handle = frame.window_handle().ok()?;
    let RawWindowHandle::Win32(raw) = handle.as_raw() else {
        return None;
    };
    let mut point = POINT::default();
    // SAFETY: the window handle is borrowed from this frame and point is writable.
    unsafe {
        GetCursorPos(&mut point).ok()?;
        ScreenToClient(HWND(raw.hwnd.get() as _), &mut point)
            .ok()
            .ok()?;
    }
    Some(egui::pos2(point.x as f32, point.y as f32) / ctx.pixels_per_point())
}
