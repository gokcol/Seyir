use crate::i18n::tr;
use crate::{
    OpenQueue, bediz,
    canvas::{self, Canvas, TransitionStyle},
    chrome::MenuScope,
    decode::{self, Decoded},
    gallery,
    layout::{self, Layout, Preferences, SlideshowDefaults},
    metadata::{self, EditableMetadata, ImageMetadata},
    output::{self, Size},
    updates,
    work::{self, Entry, ImageCache, Latest},
};
use eframe::egui::{self, Color32, RichText, Vec2};
use image::RgbaImage;
use panel_ui::{ActionButton, Glyph};
use std::{
    borrow::Cow,
    collections::{HashMap, VecDeque},
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex, mpsc},
    task::{Context, Poll, Wake, Waker},
    time::{Duration, Instant},
};

#[path = "viewer_animation.rs"]
mod animation;
#[path = "browser_rows.rs"]
mod browser_rows;
#[path = "cloud_open.rs"]
mod cloud_open;
#[path = "collections.rs"]
mod collections;
#[path = "external.rs"]
mod external;
#[path = "favourites.rs"]
mod favourites;
#[path = "viewer_files.rs"]
mod files;
#[path = "focus_check.rs"]
mod focus_check;
#[path = "folder_find.rs"]
mod folder_find;
#[path = "folder_memory.rs"]
mod folder_memory;
#[path = "folder_nav.rs"]
mod folder_nav;
#[path = "preload.rs"]
mod preload;
#[path = "shortcuts.rs"]
mod shortcuts;
#[path = "thumbnail_menu.rs"]
mod thumbnail_menu;
use folder_nav::Visit;
#[path = "viewer_edit.rs"]
mod image_edit;
pub(crate) use image_edit::Operation as ProjectOperation;
#[path = "light_color.rs"]
pub(crate) mod light_color;
#[path = "magnifier.rs"]
pub(crate) mod magnifier;
#[path = "viewer_menu.rs"]
pub(crate) mod native_menu;
#[path = "navigation.rs"]
mod navigation;
#[path = "panel_memory.rs"]
mod panel_memory;
#[path = "viewer_panels.rs"]
pub(crate) mod panel_ui;
#[path = "perspective.rs"]
mod perspective;
#[path = "recents.rs"]
mod recents;
#[path = "edit_recovery.rs"]
mod recovery;
#[path = "region_effect.rs"]
pub(crate) mod region_effect;
#[path = "remember.rs"]
mod remember;
#[path = "resize_panel.rs"]
mod resize_panel;
#[path = "stickers.rs"]
mod stickers;
#[path = "unsaved.rs"]
mod unsaved;
use unsaved::{Destination, PreviewExit};
#[path = "about.rs"]
mod about;
#[path = "browse_tools.rs"]
mod browse_tools;
#[path = "clipboard_image.rs"]
mod clipboard_image;
#[path = "collage.rs"]
mod collage;
#[path = "compare_bar.rs"]
mod compare_bar;
#[path = "compare_grid.rs"]
mod compare_grid;
#[path = "culling.rs"]
mod culling;
#[path = "drag_out.rs"]
mod drag_out;
#[path = "edit_project.rs"]
mod edit_project;
#[path = "local_edits.rs"]
mod local_edits;
#[path = "organize.rs"]
mod organize;
#[path = "picks_panel.rs"]
mod picks_panel;
#[path = "grid_preview.rs"]
mod preview;
#[path = "quick_grid.rs"]
mod quick_grid;
#[path = "split_view.rs"]
mod split_view;
#[path = "start_screen.rs"]
mod start_screen;
#[cfg(mac_app_store)]
#[path = "store_browser.rs"]
mod store_browser;
#[path = "thumbnail_disk.rs"]
mod thumbnail_disk;
use thumbnail_disk::Unavailable;
#[path = "view_tools.rs"]
mod view_tools;
pub(crate) use view_tools::pill;
#[path = "whats_new.rs"]
mod whats_new;

#[path = "browse.rs"]
mod browse;
#[cfg(test)]
#[path = "cloud_tests.rs"]
mod cloud_tests;
#[cfg(test)]
#[path = "dialog_tests.rs"]
mod dialog_tests;
#[path = "photo_fields.rs"]
mod photo_fields;
#[path = "privacy_panel.rs"]
mod privacy_panel;
#[path = "sharing.rs"]
mod sharing;
#[path = "slideshow.rs"]
mod slideshow;
enum Reply {
    ProjectRendered(u64, Result<Box<image_edit::steps::Rendered>, String>),
    OpenedProject(u64, Result<Box<edit_project::Opened>, String>),
    SavedProject(u64, Result<PathBuf, String>),
    Menu(muda::MenuId),
    Local(u64, Result<local_edits::Update, String>),
    Interrupted(u64, recovery::Draft),
    Recovered(u64, recovery::Draft, Option<Box<recovery::Restored>>),
    EditableAvailable(u64, Option<local_edits::Version>),
    LocalAvailable(u64, Option<local_edits::Version>),
    FolderPreview(u64, Option<PathBuf>),
    Downloading(u64, cloud_open::Progress),
    Preview(u64, ([u32; 2], RgbaImage)),
    Image(u64, Result<Loaded, String>),
    External(external::Changes),
    Folder(u64, Result<Vec<Entry>, String>),
    #[cfg(mac_app_store)]
    FolderDenied(u64),
    Thumbnail(
        usize,
        PathBuf,
        u32,
        Option<work::Stamp>,
        Result<RgbaImage, Unavailable>,
    ),
    Info(u64, Result<ImageMetadata, String>),
    Overlay(u64, Capture),
    SavedInfo(u64, Result<ImageMetadata, String>),
    FileOperation(Result<files::Change, String>),
    Pixels(Result<RgbaImage, String>, bool),
    SelectionPixels(Result<RgbaImage, String>),
    Printable(Result<RgbaImage, String>, String),
    SavedImage(Result<PathBuf, String>, bool),
    SavedPaste(u64, Result<PathBuf, String>),
    ImageEdited {
        token: u64,
        result: Result<Loaded, String>,
        keep_view: bool,
    },
    #[cfg(windows)]
    Edition(updates::Edition),
    Bediz(Option<bool>),
    Sent(Result<String, String>),
}

// A decode has to pass the on-disk revision check before its texture can
// be reused. Weak tickets keep queued opens from retaining old GPU images.
struct DisplayTexture {
    source: std::sync::Weak<Decoded>,
    handle: egui::TextureHandle,
    opaque: bool,
}

struct Loaded {
    reused: Option<egui::TextureHandle>,
    stamp: Option<work::Stamp>,
    image: Arc<Decoded>,
    preview: Option<RgbaImage>,
    opaque: bool,
}

impl Loaded {
    fn from_file(
        image: Arc<Decoded>,
        max_side: u32,
        stamp: Option<work::Stamp>,
        tickets: &[std::sync::Weak<DisplayTexture>],
    ) -> Self {
        if let Some(cached) = tickets
            .iter()
            .filter_map(std::sync::Weak::upgrade)
            .find(|item| std::ptr::eq(item.source.as_ptr(), Arc::as_ptr(&image)))
        {
            return Self {
                image,
                stamp,
                preview: None,
                opaque: cached.opaque,
                reused: Some(cached.handle.clone()),
            };
        }
        let mut loaded = Self::new(image, max_side);
        loaded.stamp = stamp;
        let view = loaded.preview.as_ref().unwrap_or(&loaded.image.pixels);
        loaded.opaque = loaded.image.format == "JPEG" || view.pixels().all(|p| p[3] == 255);
        loaded
    }

    fn new(image: Arc<Decoded>, max_side: u32) -> Self {
        let preview = (image.pixels.width().max(image.pixels.height()) > max_side)
            .then(|| scaled(&image.pixels, max_side));
        Self {
            image,
            preview,
            stamp: None,
            reused: None,
            opaque: false,
        }
    }
}

enum ImageRequest {
    Open(u64, PathBuf, Vec<std::sync::Weak<DisplayTexture>>),
    CheckFolderPreview(u64, PathBuf),
}

/// Both File menus use the same order, picker labels and availability.
#[derive(Clone, Copy)]
enum OpenTarget {
    Image,
    Folder,
    Zip,
    Project,
    EditProject,
}

impl OpenTarget {
    const ALL: [Self; 5] = [
        Self::Image,
        Self::Folder,
        Self::Zip,
        Self::Project,
        Self::EditProject,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Image => "Image…",
            Self::Folder => "Folder…",
            Self::Zip => "ZIP…",
            Self::Project => "Collage Project…",
            Self::EditProject => "Edit Project",
        }
    }

    fn enabled(self, viewer: &Viewer) -> bool {
        !matches!(self, Self::Project | Self::EditProject) || viewer.slideshow.is_none()
    }

    fn picker(self) -> PickKind {
        match self {
            Self::Image => PickKind::Image,
            Self::Folder => PickKind::Folder,
            Self::Zip => PickKind::Archive,
            Self::Project => PickKind::CollageOpen,
            Self::EditProject => PickKind::EditOpen,
        }
    }
}

enum PickKind {
    #[cfg(mac_app_store)]
    Access(PathBuf, u64, store_browser::Request),
    Image,
    Archive,
    Folder,
    Destination,
    SaveAs(ExportImage, Size, output::Sharing, &'static str),
    Batch,
    PrivacyCopies,
    CropFolder,
    FrameFolder(animation::Extraction),
    EditOpen,
    EditSave,
    EditFolder,
    CollageOpen,
    CollageFolder,
    CollageProject,
    CollagePhotos(Option<usize>),
    DesignPhotos,
    ReplaceAll,
    InsertFile,
    CollageReplace,
    CollageSave,
}

impl PickKind {
    fn images_only(&self) -> bool {
        matches!(
            self,
            Self::Image
                | Self::CollagePhotos(_)
                | Self::CollageReplace
                | Self::DesignPhotos
                | Self::ReplaceAll
                | Self::InsertFile
        )
    }
}

fn image_input(path: &Path) -> bool {
    decode::recognized_path(path) && path.is_file()
}

struct Picker {
    kind: PickKind,
    file: Pin<Box<dyn Future<Output = Option<Vec<PathBuf>>> + Send>>,
}

#[derive(Clone, Copy)]
enum ExportKind {
    Resize,
    Copy,
    SaveAs,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum SettingsTab {
    Interface,
    Playback,
}

struct ExportImage {
    path: PathBuf,
    source: Arc<Decoded>,
    original: Arc<Decoded>,
    angle: f32,
}

struct ExportOptions {
    destination: sharing::ExportFolder,
    proof: Option<sharing::Proof>,
    ext: &'static str,
    kind: ExportKind,
    texture: egui::TextureHandle,
    resize: Option<resize_panel::ResizePanel>,
    image: ExportImage,
    size: Size,
    sharing: output::Sharing,
}

struct Slideshow {
    slide: slideshow::Slide,
    controls: slideshow::Controls,
    current: SlideshowDefaults,
    paused: bool,
    advance_at: Option<f64>,
    restore_window: bool,
    selection: Vec<PathBuf>,
    order: Vec<PathBuf>,
}

impl Slideshow {
    // In the ordinary, unshuffled case the folder itself supplies the order.
    fn playlist(&self) -> Option<&[PathBuf]> {
        if self.current.shuffle {
            Some(&self.order)
        } else if !self.selection.is_empty() {
            Some(&self.selection)
        } else {
            None
        }
    }
}

struct Reference {
    detail: Option<Arc<Decoded>>,
    name: String,
    texture: egui::TextureHandle,
    size: [u32; 2],
    canvas: Canvas,
}

struct ImageTransition {
    style: TransitionStyle,
    name: String,
    previous: Canvas,
    texture: egui::TextureHandle,
    size: [u32; 2],
    forward: bool,
    started: Option<f64>,
    opaque: bool,
}

const LOADING_DELAY: Duration = Duration::from_millis(180);

struct Repaint(egui::Context);
impl Wake for Repaint {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }
}

struct Capture {
    byte_len: u64,
    details: Vec<(String, String)>,
}

#[derive(Default)]
struct InfoPane {
    show_missing: bool,
    overlay: Option<Capture>,
    visible: bool,
    loaded: Option<ImageMetadata>,
    draft: Option<EditableMetadata>,
    saving: bool,
    error: Option<String>,
}

fn thumbnail_budget(view: Vec2, scale: f32, dpi: f32) -> (usize, u32) {
    let visible = ((view.x / (118. * scale)).ceil() + 2.) * ((view.y / (92. * scale)).ceil() + 2.);
    let capacity = ((visible * 1.5) as usize).clamp(160, 2048);
    // 128 MiB RGBA budget even if all previews are square.
    let max_edge = (32. * 1024. * 1024. / capacity as f32).sqrt() as u32;
    let edge = ((130. * dpi * scale).clamp(128., 512.) as u32)
        .next_multiple_of(32)
        .min(max_edge);
    (capacity, edge)
}

const CLOUD_RECHECK: Duration = Duration::from_secs(15);

struct Thumbnail {
    texture: Result<egui::TextureHandle, Unavailable>,
    requested_edge: u32,
    stamp: Option<work::Stamp>,
    seen: std::cell::Cell<u64>,
}

pub(crate) struct ThumbnailCache {
    images: HashMap<PathBuf, Thumbnail>,
    order: VecDeque<PathBuf>,
    pending: [Option<PathBuf>; 3],
    capacity: usize,
    edge: u32,
    pixels: usize,
    frame: u64,
}

impl ThumbnailCache {
    pub(crate) fn new() -> Self {
        Self {
            images: HashMap::new(),
            order: VecDeque::new(),
            pending: Default::default(),
            capacity: 160,
            edge: 110,
            pixels: 0,
            frame: 1,
        }
    }

    pub(crate) fn texture(&self, path: &Path) -> Option<&egui::TextureHandle> {
        let item = self.images.get(path)?;
        item.seen.set(self.frame);
        item.texture.as_ref().ok()
    }

    pub(crate) fn online_only(&self, path: &Path) -> bool {
        matches!(
            self.images.get(path).map(|item| &item.texture),
            Some(Err(Unavailable::OnlineOnly(_)))
        )
    }

    fn opened(&mut self, path: &Path) {
        if self.online_only(path) {
            self.remove(path);
        }
    }

    pub(crate) fn label<'a>(&self, path: &Path, name: &'a str) -> Cow<'a, str> {
        if self.online_only(path) {
            Cow::Owned(format!("{name} · {}", tr("Online only")))
        } else {
            Cow::Borrowed(name)
        }
    }

    pub(crate) fn needs(&self, path: &Path, display_edge: f32) -> bool {
        let Some(item) = self.images.get(path) else {
            return true;
        };
        item.seen.set(self.frame);
        match &item.texture {
            Err(Unavailable::Failed) => false,
            Err(Unavailable::OnlineOnly(checked)) => checked.elapsed() >= CLOUD_RECHECK,
            Ok(texture) => {
                // Small originals may already be at their native resolution.
                let edge = item.requested_edge as f32;
                edge < display_edge.min(self.edge as f32) && texture.size_vec2().max_elem() >= edge
            }
        }
    }

    fn remove(&mut self, path: &Path) {
        if let Some(item) = self.images.remove(path) {
            if let Ok(tex) = item.texture {
                self.pixels -= tex.size().iter().product::<usize>();
            }
            self.order.retain(|p| p != path);
        }
    }

    fn trim(&mut self) {
        // A mix of preview sizes can survive a resize. Bound the actual RGBA
        // allocation as well as the item count, evicting only as needed.
        while (self.order.len() > self.capacity || self.pixels > 32 * 1024 * 1024)
            && let Some(old) = self.order.pop_front()
        {
            if let Some(Ok(tex)) = self.images.remove(&old).map(|item| item.texture) {
                self.pixels -= tex.size().iter().product::<usize>();
            }
        }
    }

    #[cfg(test)]
    fn insert(
        &mut self,
        path: PathBuf,
        edge: u32,
        texture: Result<egui::TextureHandle, Unavailable>,
    ) {
        self.insert_stamped(path, edge, None, texture);
    }

    fn insert_stamped(
        &mut self,
        path: PathBuf,
        edge: u32,
        stamp: Option<work::Stamp>,
        texture: Result<egui::TextureHandle, Unavailable>,
    ) {
        if let Some(old) = self.images.get_mut(&path)
            && old.texture.is_ok()
            && !matches!(texture, Err(Unavailable::OnlineOnly(_)))
            && (old.requested_edge >= edge || texture.is_err())
        {
            old.requested_edge = old.requested_edge.max(edge);
            return;
        }
        self.remove(&path);
        if let Ok(tex) = &texture {
            self.pixels += tex.size().iter().product::<usize>();
        }
        self.order.push_back(path.clone());
        self.images.insert(
            path,
            Thumbnail {
                texture,
                requested_edge: edge,
                stamp,
                seen: Default::default(),
            },
        );
        self.trim();
    }
}

pub struct Viewer {
    touch_input: crate::touch::TouchInput,
    #[cfg(mac_app_store)]
    store: store_browser::StoreBrowser,
    menu_bar: Option<native_menu::MenuBar>,
    incoming: OpenQueue,
    replies: mpsc::Receiver<Reply>,
    sender: mpsc::Sender<Reply>,
    decode: Latest<ImageRequest>,
    folders: Latest<browse::Scan>,
    browse: browse::Browse,
    show_hidden_folders: bool,
    tools: view_tools::Tools,
    magnifier_save_at: Option<f64>,
    extras: navigation::Extras,
    local: local_edits::LocalEdits,
    edit_project: Option<edit_project::Document>,
    recovery: recovery::Recovery,
    organizer: Option<organize::Organizer>,
    batch: Option<sharing::Batch>,
    privacy: Option<Box<privacy_panel::Dialog>>,
    collage: Option<collage::Editor>,
    folder_generation: Arc<std::sync::atomic::AtomicU64>,
    nearby: Latest<Vec<PathBuf>>,
    preload_forward: bool,
    disk_cache: thumbnail_disk::Cache,
    thumbs: [Latest<(PathBuf, u32, Option<usize>)>; 3],
    details: Latest<(u64, PathBuf, bool)>,
    picker: Option<Picker>,
    export: Option<ExportOptions>,
    save_confirmation: Option<ExportImage>,
    file_controls: files::Controls,
    saving_image: bool,
    pending_leave: Option<Destination>,
    preview_exit: Option<PreviewExit>,
    closing: bool,
    printing: bool,
    image_request: u64,
    folder_request: u64,
    file: Option<PathBuf>,
    recents: recents::Recents,
    recent_projects: recents::Recents,
    favourites: favourites::Favourites,
    folder: Option<PathBuf>,
    entries: Vec<Entry>,
    index_hint: std::cell::Cell<Option<usize>>,
    preview_folder_image: bool,
    folder_find: Option<folder_find::Find>,
    folder_places: folder_find::Places,
    picture: Option<(Arc<Decoded>, egui::TextureHandle)>,
    original: Option<Arc<Decoded>>,
    edit_history: image_edit::EditHistory,
    editing_image: bool,
    crop: Option<image_edit::CropSession>,
    perspective: Option<perspective::Session>,
    max_texture_side: u32,
    textures: VecDeque<Arc<DisplayTexture>>,
    thumbnails: ThumbnailCache,
    external: external::Watch,
    canvas: Canvas,
    image_menu_anchor: Option<egui::Pos2>,
    reference: Option<Reference>,
    compare_next: Option<(u64, PathBuf)>,
    animation: Option<animation::Player>,
    copied_edits: Arc<Vec<image_edit::Operation>>,
    copied_adjustments: Option<light_color::Adjustments>,
    app_icon: egui::TextureHandle,
    layout: Layout,
    appearance: egui::ThemePreference,
    next_layout: Option<Layout>,
    settings_open: bool,
    bindings: shortcuts::Bindings,
    settings_tab: SettingsTab,
    updates: updates::State,
    news: whats_new::Notice,
    loop_browsing: bool,
    lock_zoom: bool,
    keep_position: bool,
    thumbnail_size: layout::ThumbnailSize,
    shortcuts_open: bool,
    about: Option<about::Page>,
    caption_since: Instant,
    boundary_hint: Option<&'static str>,
    browse_transition: TransitionStyle,
    slideshow_defaults: SlideshowDefaults,
    slideshow: Option<Slideshow>,
    transition: Option<ImageTransition>,
    info: InfoPane,
    browser: bool,
    folder_preference: Option<bool>,
    sort: work::Sort,
    strip: bool,
    focus_strip: bool,
    focus_folder_file: bool,
    clipboard: Option<arboard::Clipboard>,
    copying: bool,
    bediz: Option<bool>,
    status: String,
    status_until: Option<Instant>,
    error: bool,
    loading: bool,
}

impl Viewer {
    pub fn new(creation: &eframe::CreationContext<'_>, incoming: OpenQueue) -> Self {
        let ctx = &creation.egui_ctx;
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        let preferences = Preferences::load();
        preferences.language.activate();
        crate::theme::install_ui_font(ctx, false);
        let layout = preferences.layout;
        crate::theme::set_appearance(ctx, preferences.appearance);
        crate::theme::apply(ctx, layout);
        let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/seyir.png"))
            .expect("Seyir icon");
        let app_icon = ctx.load_texture(
            "Seyir app mark",
            egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            ),
            egui::TextureOptions::LINEAR,
        );
        let (tx, rx) = mpsc::channel();
        let cache = Arc::new(Mutex::new(ImageCache::default()));
        let max_side = ctx.input(|i| i.max_texture_side).clamp(1024, 4096) as u32;

        let decode = {
            let post = post(tx.clone(), ctx.clone());
            let cache = cache.clone();
            Latest::cancellable(move |request: ImageRequest, cancelled| {
                let (token, path, tickets) = match request {
                    ImageRequest::CheckFolderPreview(token, path) => {
                        // A folder visit isn't an explicit request to download
                        // its first (or remembered) photo. Probe off the UI thread.
                        let local = !decode::online_only(&path);
                        if !cancelled() {
                            post(Reply::FolderPreview(token, local.then_some(path)));
                        }
                        return;
                    }
                    ImageRequest::Open(token, path, tickets) => (token, path, tickets),
                };
                let mut stamp = None;
                let mut monitor = None;
                let result = ImageCache::load_with(&cache, &path, |revision, miss| {
                    if crate::archive::parent(&path).is_none() {
                        stamp = Some(revision);
                        if miss && !cancelled() && decode::online_only(&path) {
                            monitor = Some(cloud_open::watch(&path, token, post.clone()));
                            return;
                        }
                        if miss
                            && !cancelled()
                            && let Some(preview) = decode::progressive(&path, revision.len)
                            && !cancelled()
                        {
                            post(Reply::Preview(token, preview));
                        }
                    }
                });
                if !cancelled() {
                    let loaded =
                        result.map(|image| Loaded::from_file(image, max_side, stamp, &tickets));
                    if !cancelled() {
                        post(Reply::Image(token, loaded));
                    }
                }
            })
        };
        let folder_generation = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let folders = {
            let post = post(tx.clone(), ctx.clone());
            let generation = folder_generation.clone();
            // Stat the directory on the existing worker. Unlike change notifications
            // this works for sandboxed and aliased directories without opening a
            // recursive watch on the user's home folder. A new token forces a rescan.
            let mut previous = None;
            Latest::start(
                move |(token, path, sort, scope, picks, show_hidden): browse::Scan| {
                    let stamp = path.metadata().ok().and_then(|m| m.modified().ok());
                    if stamp.is_some() && previous == Some((token, stamp)) {
                        return;
                    }
                    let cancelled =
                        || generation.load(std::sync::atomic::Ordering::Relaxed) != token;
                    let result = scope.scan(&path, sort, &picks, show_hidden, cancelled);
                    // A disconnected volume may return with the same timestamp.
                    previous = result.is_ok().then_some((token, stamp));
                    if !cancelled() {
                        #[cfg(mac_app_store)]
                        if result.is_err()
                            && scope.selection.is_none()
                            && store_browser::denied(&path)
                        {
                            post(Reply::FolderDenied(token));
                            return;
                        }
                        post(Reply::Folder(token, result));
                    }
                },
            )
        };
        let nearby = preload::worker(cache.clone());
        // Each slot owns at most one visible request. Refill it from the newest
        // viewport as soon as it finishes, without waiting for a whole batch.
        let disk_cache = thumbnail_disk::Cache::new();
        let thumbs = std::array::from_fn(|slot| {
            let post = post(tx.clone(), ctx.clone());
            let disk = disk_cache.clone();
            let cache = cache.clone();
            Latest::start(move |(path, edge, ticket): (PathBuf, u32, Option<usize>)| {
                let (stamp, image) =
                    disk.load_stamped(&path, edge, ticket, || ImageCache::cached(&cache, &path));
                post(Reply::Thumbnail(slot, path, edge, stamp, image));
            })
        });
        let details = {
            let post = post(tx.clone(), ctx.clone());
            Latest::start(move |(token, path, full): (u64, PathBuf, bool)| {
                if full {
                    post(Reply::Info(token, metadata::read(&path)))
                } else if let Some(byte_len) = crate::archive::byte_len(&path) {
                    // The overlay needs no editable XMP or ICC profile. Avoid
                    // loading the entire original just to show capture data.
                    let details = metadata::capture_tags(&path).unwrap_or_default();
                    post(Reply::Overlay(token, Capture { byte_len, details }));
                }
            })
        };
        // Headless viewers supply their own integration state. Avoid probing installed apps in tests.
        if !cfg!(test) {
            let check_bediz = post(tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                check_bediz(Reply::Bediz(
                    bediz::detect().map(|app| app.supports_file_open()),
                ));
            });
        }
        #[cfg(windows)]
        if !cfg!(test) {
            let notify = post(tx.clone(), ctx.clone());
            std::thread::spawn(move || notify(Reply::Edition(updates::Edition::detect())));
        }
        let mut viewer = Self {
            touch_input: crate::touch::TouchInput::new(creation),
            #[cfg(mac_app_store)]
            store: store_browser::StoreBrowser::new(),
            menu_bar: None,
            incoming,
            browse: browse::Browse::load(),
            show_hidden_folders: preferences.show_hidden_folders,
            tools: Default::default(),
            magnifier_save_at: None,
            extras: navigation::Extras::load(),
            recovery: recovery::Recovery::new(),
            edit_project: None,
            local: local_edits::LocalEdits::new(post(tx.clone(), ctx.clone())),
            organizer: None,
            batch: None,
            privacy: None,
            collage: None,
            replies: rx,
            sender: tx,
            decode,
            folders,
            folder_generation,
            nearby,
            preload_forward: true,
            thumbs,
            disk_cache,
            details,
            picker: None,
            export: None,
            save_confirmation: None,
            file_controls: files::Controls::default(),
            saving_image: false,
            pending_leave: None,
            preview_exit: None,
            closing: false,
            printing: false,
            image_request: 0,
            folder_request: 0,
            file: None,
            recents: recents::Recents::load(),
            recent_projects: recents::Recents::projects(),
            favourites: favourites::Favourites::load(
                preferences.folder_covers,
                preferences.favourites_collapsed,
            ),
            folder: None,
            entries: Vec::new(),
            index_hint: Default::default(),
            preview_folder_image: false,
            folder_find: None,
            folder_places: folder_find::Places::load(),
            picture: None,
            original: None,
            edit_history: Default::default(),
            editing_image: false,
            crop: None,
            perspective: None,
            max_texture_side: max_side,
            textures: VecDeque::new(),
            thumbnails: ThumbnailCache::new(),
            external: external::Watch::new(cache),
            canvas: Canvas::default(),
            image_menu_anchor: None,
            reference: None,
            compare_next: None,
            animation: None,
            copied_edits: Default::default(),
            copied_adjustments: None,
            app_icon,
            layout,
            appearance: preferences.appearance,
            next_layout: None,
            settings_open: false,
            news: whats_new::Notice::load(),
            bindings: shortcuts::Bindings::load(),
            settings_tab: SettingsTab::Interface,
            updates: updates::State::default(),
            loop_browsing: preferences.loop_browsing,
            lock_zoom: preferences.lock_zoom,
            keep_position: preferences.keep_position,
            thumbnail_size: preferences.thumbnail_size,
            shortcuts_open: false,
            about: None,
            caption_since: Instant::now(),
            boundary_hint: None,
            browse_transition: preferences.browse_transition,
            slideshow_defaults: preferences.slideshow,
            slideshow: None,
            transition: None,
            info: InfoPane {
                visible: preferences.image_info,
                ..InfoPane::default()
            },
            browser: layout.initial_folder_visibility(preferences.folder),
            folder_preference: preferences.folder,
            sort: work::Sort::Name,
            strip: preferences.strip,
            focus_strip: true,
            focus_folder_file: false,
            clipboard: None,
            copying: false,
            bediz: None,
            status: String::new(),
            status_until: None,
            error: false,
            loading: false,
        };
        viewer.tools.magnifier.options = preferences.into();
        if !cfg!(mac_app_store)
            && viewer.incoming.lock().is_ok_and(|queue| queue.is_empty())
            && let Some(dirs) = directories::BaseDirs::new()
        {
            viewer.index_folder(dirs.home_dir().to_owned());
        }
        viewer
    }

    fn display_photo(&mut self, ctx: &egui::Context, loaded: Loaded) {
        self.extras.file_bytes = loaded.stamp.map(|s| s.len);
        self.external.bind(self.image_request, loaded.stamp);
        let texture = self.texture(ctx, &loaded);

        self.tools.original = Some(texture.clone());
        self.original = Some(loaded.image.clone());
        self.animation = self.file.as_deref().and_then(|path| {
            animation::Player::start(ctx, path, &loaded.image.format, self.max_texture_side)
        });
        self.picture = Some((loaded.image, texture));
        self.extras.tint = self
            .picture
            .as_ref()
            .map(|(img, _)| navigation::tint(&img.pixels));
        self.discover_local();
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(reply) = self.replies.try_recv() {
            match reply {
                Reply::External(changes) => self.receive_external(ctx, changes),
                Reply::Downloading(token, progress)
                    if token == self.image_request && self.loading =>
                {
                    self.browse.download = Some(progress);
                    self.status = progress.label();
                }
                Reply::Preview(token, (size, preview))
                    if token == self.image_request && self.loading && self.picture.is_none() =>
                {
                    self.transition = Some(ImageTransition {
                        style: TransitionStyle::Instant,
                        name: self.file.as_deref().map(path_name).unwrap_or_default(),
                        texture: load_texture(ctx, "loading-preview", &preview),
                        size,
                        previous: self.canvas.clone(),
                        forward: true,
                        started: None,
                        opaque: false,
                    });
                }
                Reply::Image(token, result) if token == self.image_request => {
                    self.browse.download = None;
                    self.loading = false;
                    match result {
                        Ok(loaded) => {
                            if let Some(t) = &mut self.transition {
                                t.opaque = loaded.opaque;
                            }
                            self.caption_since = Instant::now();
                            self.display_photo(ctx, loaded);
                            if let Some(transition) = &mut self.transition {
                                // Only fade in from the background on the initial open.
                                self.browse.loading_since = None;
                                if transition.style == TransitionStyle::Instant {
                                    self.transition = None;
                                } else {
                                    transition.started = Some(ctx.input(|input| input.time));
                                }
                            }
                            self.clear_status();
                            if let Some(path) = self.file.clone() {
                                self.thumbnails.opened(&path);
                                if let Some(i) = self.current_index() {
                                    self.entries[i].online_only = false;
                                }
                                self.record_history(&path);
                            }
                            if let Some((request, second)) = self.compare_next.take()
                                && request == token
                            {
                                self.pin_for_compare();
                                self.load_file(second, TransitionStyle::Instant, true);
                            } else {
                                self.prepare_neighbors();
                            }
                        }
                        Err(error) => {
                            self.transition = None;
                            self.report(Err(error));
                        }
                    }
                }
                #[cfg(mac_app_store)]
                Reply::FolderDenied(token) if token == self.folder_request => {
                    self.store.denied = true;
                    self.store.after_scan = None;
                    self.browse.panel_selection.clear();
                    self.tools.grid = None;
                    self.tools.grid_return = None;
                    self.entries.clear();
                    self.update_pick_state();
                }
                Reply::FolderPreview(token, path)
                    if token == self.folder_request
                        && self.preview_folder_image
                        && self.file.is_none()
                        && self.tools.grid.is_none() =>
                {
                    if let Some(path) = path {
                        if self
                            .entries
                            .iter()
                            .any(|e| !e.directory && crate::work::same_path(&e.path, &path))
                        {
                            self.open_file(path);
                        }
                    } else {
                        self.transition = None;
                    }
                }
                Reply::Folder(token, result) if token == self.folder_request => match result {
                    Ok(items) => {
                        self.browse.scanned_sort = Some(self.sort);
                        self.browse.offline_attempts = 0;
                        let reconnected = self.browse.unavailable.take().is_some();
                        if reconnected {
                            self.thumbnails
                                .images
                                .retain(|_, thumb| thumb.texture.is_ok());
                            self.thumbnails
                                .order
                                .retain(|p| self.thumbnails.images.contains_key(p));
                        }
                        if self.preview_folder_image
                            && self.file.is_none()
                            && !items.iter().any(|e| !e.directory)
                        {
                            self.transition = None;
                        }
                        let old_index = self.current_index();
                        let old_start = self.entries.partition_point(|e| e.directory);
                        let new_start = items.partition_point(|e| e.directory);
                        let old = &self.entries[old_start..];
                        let new = &items[new_start..];
                        // Directory timestamps also change for unrelated files.
                        // Only rebuild image-dependent views when their order changes.
                        let images_changed = old.len() != new.len()
                            || old.iter().zip(new).any(|(a, b)| {
                                a.path != b.path
                                    || a.archive_member != b.archive_member
                                    || a.online_only != b.online_only
                                    || a.taken != b.taken
                                    || a.modified != b.modified
                            });
                        if images_changed {
                            self.tools.grid_return = None;
                        }
                        if images_changed && let Some(grid) = &mut self.tools.grid {
                            grid.update_entries(old, new);
                        }
                        if images_changed || old_start != new_start {
                            if let Some(find) = &mut self.folder_find {
                                find.invalidate();
                            }
                            picks_panel::remap(
                                &mut self.browse.panel_selection,
                                &self.entries,
                                &items,
                            );
                            if let Some(editor) = &mut self.collage {
                                editor.remap_browser(&self.entries, &items);
                            }
                        }
                        self.entries = items;
                        #[cfg(mac_app_store)]
                        if let Some((scan, image, forward)) = self.store.after_scan.take()
                            && scan == token
                            && image == self.image_request
                        {
                            self.navigate(forward);
                        }
                        if images_changed || old_start != new_start {
                            self.update_pick_state();
                        }
                        let shuffle = self.slideshow.as_ref().is_some_and(|s| s.current.shuffle);
                        let selection_show = self
                            .slideshow
                            .as_ref()
                            .is_some_and(|s| !s.selection.is_empty());
                        if images_changed && shuffle && !selection_show {
                            self.reset_shuffle();
                        }
                        if !selection_show
                            && self.current_index().is_none()
                            && self.file.is_some()
                            && self.tools.grid.is_none()
                            && (old_index.is_some() || self.browse.scope.active())
                            && !self.image_dialog_open()
                            && !self.editing_image
                            && !self.saving_image
                            && !self.metadata_changed()
                            && !self.has_pixel_edits()
                            && self.canvas.angle == 0.
                            && let Some(e) = self
                                .entries
                                .get(old_index.unwrap_or_default())
                                .filter(|e| !e.directory && !self.cloud_only(e))
                                .or_else(|| {
                                    self.entries
                                        .iter()
                                        .find(|e| !e.directory && !self.cloud_only(e))
                                })
                        {
                            self.open_file(e.path.clone());
                        }
                        self.focus_folder_file |= images_changed || old_start != new_start;
                        self.focus_strip |= images_changed;
                        if self.tools.grid.is_none()
                            && self.preview_folder_image
                            && self.file.is_none()
                            && let Some(path) = self
                                .folder_places
                                .selection(self.folder.as_deref(), &self.entries)
                        {
                            self.decode.submit(ImageRequest::CheckFolderPreview(
                                self.folder_request,
                                path,
                            ));
                        } else if reconnected
                            && !self.loading
                            && self.picture.is_none()
                            && let Some(file) = self.file.clone()
                            && self.current_index().is_some()
                        {
                            self.open_file(file);
                        } else if self.file.is_none()
                            && !self.browse.private
                            && let Some(dir) = &self.folder
                        {
                            self.extras.trail.record(dir);
                        } else if images_changed && !shuffle {
                            self.prepare_neighbors();
                        }
                    }
                    Err(error) => {
                        if self.file.is_none() {
                            self.transition = None;
                        }
                        if self.browse.scope.all_picks
                            || self.browse.scope.selection.is_some()
                            || self.in_archive()
                        {
                            self.report(Err(error));
                        } else {
                            // Leave the active photo, edits and navigation state intact.
                            // Surface the outage in Browse, without a repeating toast.
                            if self.browse.unavailable.is_none() && !self.browser && !self.error {
                                self.flash_caption("Folder unavailable");
                            }
                            self.browse.offline_attempts =
                                self.browse.offline_attempts.saturating_add(1);
                            self.browse.unavailable = Some(error);
                            self.nearby.submit(Vec::new());
                        }
                    }
                },
                Reply::Thumbnail(slot, path, edge, stamp, image) => {
                    let expected = self.thumbnails.pending[slot].take();
                    if expected.as_ref() == Some(&path) {
                        if let Err(Unavailable::OnlineOnly(checked)) = &image {
                            // An explicit open can finish downloading the photo
                            // while an older probe is still in the reply queue.
                            if self.file.as_ref() == Some(&path)
                                && self.picture.is_some()
                                && *checked < self.caption_since
                            {
                                continue;
                            }
                            ctx.request_repaint_after(CLOUD_RECHECK);
                        }
                        let texture =
                            image.map(|pixels| load_texture(ctx, "Seyir thumbnail", &pixels));
                        self.thumbnails.insert_stamped(path, edge, stamp, texture);
                    }
                }
                Reply::Overlay(token, info) if token == self.image_request => {
                    self.info.overlay = Some(info)
                }
                Reply::Info(token, result) if token == self.image_request => {
                    self.receive_info(result)
                }
                Reply::SavedInfo(token, result) if token == self.image_request => {
                    self.info.saving = false;
                    let saved = result.is_ok();
                    self.report(
                        result
                            .as_ref()
                            .map(|_| "Metadata saved.".into())
                            .map_err(Clone::clone),
                    );
                    self.receive_info(result);
                    if saved {
                        self.rebase_external();
                        self.metadata_saved(ctx);
                    }
                }
                Reply::SavedInfo(_, result) => {
                    self.info.saving = false;
                    self.report(result.map(|_| "Metadata saved.".into()));
                }
                Reply::Interrupted(id, draft)
                    if id == self.local.request && !self.browse.private =>
                {
                    self.recovery.offer = Some(draft);
                }
                Reply::Recovered(id, draft, restored) if id == self.image_request => {
                    self.finish_recovery(ctx, draft, restored);
                }
                Reply::EditableAvailable(id, v) if id == self.local.request => {
                    self.local.update_editable(v)
                }
                Reply::LocalAvailable(id, version) if id == self.local.request => {
                    self.local.update(version);
                    // The path index can only suggest an edit until the probe
                    // checks both saved formats against these decoded pixels.
                    self.verify_edit_badge();
                }
                Reply::Local(token, result) => self.finish_local(ctx, token, result),
                Reply::Menu(id) => self.native_menu_event(ctx, &id),
                Reply::FileOperation(result) => self.finish_file_operation(result),
                Reply::SelectionPixels(result) => {
                    self.copying = false;
                    // Build the small notification before handing ownership to the clipboard.
                    // A clipboard error replaces it in this same frame.
                    if let Ok(pixels) = &result
                        && let Some(crop) =
                            self.crop.as_mut().filter(|c| c.selection.is_area_editor())
                    {
                        crop.selection.notify_copy(ctx, pixels);
                    }
                    let result = result.and_then(|image| self.copy_to_clipboard(image));
                    if let Some(crop) = self.crop.as_mut().filter(|c| c.selection.is_area_editor())
                    {
                        if let Err(error) = result {
                            crop.selection.notify(ctx, error);
                        }
                    } else {
                        self.report(result);
                    }
                }
                Reply::Pixels(result, show_bediz) => {
                    self.copying = false;
                    let result = result.and_then(|image| self.copy_to_clipboard(image));
                    if show_bediz && result.is_ok() {
                        let post = post(self.sender.clone(), ctx.clone());
                        std::thread::spawn(move || {
                            let result = bediz::detect()
                                .ok_or("Bediz is no longer installed.".into())
                                .and_then(|app| app.show())
                                .map(|_| "Paste the copied image into Bediz.".into());
                            post(Reply::Sent(result));
                        });
                    }
                    self.report(result);
                }
                Reply::Printable(result, title) => {
                    self.printing = false;
                    match result.and_then(|pixels| crate::printing::print(&pixels, &title)) {
                        Ok(true) => self.report(Ok("Image sent to printer.".into())),
                        Ok(false) => {}
                        Err(error) => self.report(Err(error)),
                    }
                }
                Reply::SavedPaste(token, result) => {
                    self.finish_recipe(result.as_ref().ok());
                    self.saving_image = false;
                    if self.image_request == token {
                        match result {
                            Ok(path) if self.pending_leave.is_some() => {
                                self.report(Ok(format!("{} · {}", tr("Saved"), path_name(&path))));
                                self.continue_leaving(ctx);
                            }
                            Ok(path) => {
                                self.load_file(path, TransitionStyle::Instant, true);
                                self.refresh_folder();
                            }
                            Err(e) => self.report(Err(e)),
                        }
                    }
                }
                Reply::OpenedProject(token, result) if token == self.image_request => {
                    self.finish_project_open(ctx, result)
                }
                Reply::SavedProject(token, result) if token == self.image_request => {
                    self.finish_project_save(ctx, result)
                }
                Reply::SavedProject(_, _) => self.saving_image = false,
                Reply::SavedImage(result, original) => {
                    if !original {
                        self.finish_recipe(result.as_ref().ok());
                    }
                    self.saving_image = false;
                    match result {
                        Ok(path) => {
                            if path.parent() == self.folder.as_deref() {
                                self.thumbnails.remove(&path);
                                self.refresh_folder();
                            }
                            self.report(Ok(format!("{} · {}", tr("Saved"), path_name(&path))));
                            if self.pending_leave.is_some() {
                                self.continue_leaving(ctx);
                            } else if original && self.file.as_ref() == Some(&path) {
                                let draft = self.take_metadata_changes();
                                self.reload_saved_image(ctx, path.clone());
                                self.info.draft = draft;
                            }
                        }
                        Err(error) => self.report(Err(error)),
                    }
                }
                Reply::ProjectRendered(token, result) if token == self.image_request => {
                    self.finish_project_render(ctx, result)
                }
                Reply::ImageEdited {
                    token,
                    result,
                    keep_view,
                } if token == self.image_request => {
                    self.receive_image_edit(ctx, result, keep_view);
                }
                #[cfg(windows)]
                Reply::Edition(edition) => self.updates.set_edition(edition),
                Reply::Bediz(compatibility) => self.bediz = compatibility,
                Reply::Sent(result) => self.report(result),
                _ => {}
            }
        }
    }

    fn receive_info(&mut self, result: Result<ImageMetadata, String>) {
        match result {
            Ok(info) => {
                if self.info.loaded.is_some() || self.info.draft.is_none() {
                    self.info.draft = info.editable.clone();
                }
                self.info.loaded = Some(info);
                self.info.error = None;
            }
            Err(error) => self.info.error = Some(error),
        }
    }

    fn copy_to_clipboard(&mut self, image: RgbaImage) -> Result<String, String> {
        if self.clipboard.is_none() {
            self.clipboard =
                Some(arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?);
        }
        let clipboard = self.clipboard.as_mut().expect("initialized clipboard");
        clipboard
            .set_image(arboard::ImageData {
                width: image.width() as usize,
                height: image.height() as usize,
                bytes: Cow::Owned(image.into_raw()),
            })
            .map_err(|e| format!("Cannot copy image: {e}"))?;
        Ok("Image copied to clipboard.".into())
    }

    fn texture(&mut self, ctx: &egui::Context, loaded: &Loaded) -> egui::TextureHandle {
        // Texture reuse must not retain a full-size photo after the decode
        // cache, editor and undo history have all released it.
        self.textures
            .retain(|entry| entry.source.strong_count() != 0);
        let key = Arc::downgrade(&loaded.image);
        if let Some(index) = self
            .textures
            .iter()
            .position(|entry| entry.source.ptr_eq(&key))
            && let Some(entry) = self.textures.remove(index)
        {
            let texture = entry.handle.clone();
            self.textures.push_back(entry);
            return texture;
        }
        if let Some(texture) = &loaded.reused {
            // An unrelated edit may have evicted this entry in transit.
            return texture.clone();
        }
        let pixels = loaded.preview.as_ref().unwrap_or(&loaded.image.pixels);
        let texture = load_texture(ctx, "Seyir image", pixels);
        const BUDGET: usize = 80 * 1024 * 1024;
        let bytes = pixels.as_raw().len();
        if bytes <= BUDGET {
            while (self.textures.len() >= 3
                || self
                    .textures
                    .iter()
                    .map(|entry| entry.handle.byte_size())
                    .sum::<usize>()
                    + bytes
                    > BUDGET)
                && self.textures.pop_front().is_some()
            {}
            self.textures.push_back(Arc::new(DisplayTexture {
                source: key,
                handle: texture.clone(),
                opaque: loaded.opaque,
            }));
        }
        texture
    }

    fn clear_status(&mut self) {
        self.status.clear();
        self.status_until = None;
        self.error = false;
        self.extras.notice = None;
    }

    // Keep the top of the photo free of earlier confirmations. Loading, errors
    // and the separate Undo action have their own lifetimes.
    fn clear_confirmation(&mut self) {
        self.browse.note = None;
        if self.status_until.take().is_some() {
            self.status.clear();
        }
    }

    fn flash_caption(&mut self, label: &'static str) {
        self.clear_confirmation();
        self.browse.note = Some((label, Instant::now()));
    }

    fn report(&mut self, result: Result<String, String>) {
        self.clear_status();
        // A fresh action replaces any earlier caption. Reloading after Save
        // clears the loading status but must leave the brief Saved caption.
        self.browse.note = None;
        let message = match result {
            Ok(message) => message,
            Err(error) => {
                self.error = true;
                self.status = error;
                return;
            }
        };
        if self.picture.is_some() {
            let feedback = if message == "Image copied to clipboard." {
                Some("Copied")
            } else if message.starts_with(&format!("{} · ", tr("Saved")))
                || message == "Metadata saved."
            {
                Some("Saved")
            } else {
                None
            };
            if let Some(label) = feedback {
                self.flash_caption(label);
                return;
            }
        }
        self.status = message;
        self.status_until = Some(Instant::now() + Duration::from_secs(3));
    }

    fn in_archive(&self) -> bool {
        self.file
            .as_deref()
            .and_then(crate::archive::parent)
            .is_some()
    }

    fn open_path(&mut self, path: PathBuf) {
        let path = absolute(path);
        if path.is_dir() || crate::archive::is_archive(&path) {
            self.open_folder(path);
        } else {
            self.open_file(path);
        }
    }

    fn open_folder(&mut self, path: PathBuf) {
        self.visit_folder(path, Visit::Open);
    }

    fn visit_folder(&mut self, path: PathBuf, visit: Visit) {
        #[cfg(mac_app_store)]
        {
            self.store.access.restore(&path);
            if !crate::archive::is_archive(&path) && store_browser::denied(&path) {
                self.request_access(path, store_browser::Request::Browse(visit));
                return;
            }
        }
        if self.folder.as_ref() == Some(&path)
            && self.file.is_some()
            && !self.browse.scope.all_picks
        {
            self.favourites.return_to_browse();
            self.set_browser_visible(true);
            if self.browse.scope.active() {
                self.clear_scope();
            }
            self.refresh_folder();
            self.focus_folder_file = true;
            self.focus_strip = true;
            return;
        }
        if !self.guard_edits(Destination::Folder(path.clone(), visit)) {
            self.finish_folder_visit(path, visit);
        }
    }

    fn hold_picture(&mut self, style: TransitionStyle, forward: bool) {
        // Hold the last rendered texture until the new file is ready, even
        // for Instant. The outgoing pixels never become the new file's data.
        self.transition = if let Some((image, texture)) = &self.picture {
            Some(ImageTransition {
                style,
                name: self.file.as_deref().map(path_name).unwrap_or_default(),
                previous: self.canvas.clone(),
                texture: texture.clone(),
                size: [image.pixels.width(), image.pixels.height()],
                forward,
                opaque: false,
                started: None,
            })
        } else {
            self.transition.take().map(|mut transition| {
                transition.forward = forward;
                transition.style = style;
                transition.started = None;
                transition
            })
        };
    }

    fn load_folder(&mut self, path: PathBuf) {
        self.set_browser_visible(true);
        self.hold_picture(TransitionStyle::Instant, true);
        self.nearby.submit(Vec::new());
        self.file = None;
        self.picture = None;
        self.clear_image_edits();
        self.loading = false;
        self.image_request = self.image_request.wrapping_add(1);
        self.clear_info();
        self.index_folder(path);
        self.preview_folder_image = true;
    }

    fn index_folder(&mut self, path: PathBuf) {
        if !self.browse.private {
            self.browse.trail.record(&path);
        }
        self.restore_folder_view(&path);
        self.favourites.return_to_browse();
        self.end_review();
        self.tools.grid = None;
        self.browse.scope = Default::default();
        self.browse.scanned_sort = None;
        self.browse.panel_selection.clear();
        self.folder_find = None;
        self.folder = Some(path);
        self.browse.unavailable = None;
        self.browse.offline_attempts = 0;
        self.entries.clear();
        self.browse.has_picks = false;
        self.preview_folder_image = false;
        self.refresh_folder();
    }

    fn refresh_folder(&mut self) {
        if let Some(find) = &mut self.folder_find {
            find.invalidate();
        }
        #[cfg(mac_app_store)]
        {
            self.store.denied = false;
            self.store.after_scan = None;
        }
        if self.folder.is_some() {
            self.folder_request = self.folder_request.wrapping_add(1);
            self.folder_generation
                .store(self.folder_request, std::sync::atomic::Ordering::Relaxed);
            self.check_folder();
        }
    }
    fn check_folder(&mut self) {
        #[cfg(mac_app_store)]
        if self.store.denied {
            return;
        }
        if let Some(path) = &self.folder {
            self.browse.checked = Some(Instant::now());
            self.folders.submit((
                self.folder_request,
                path.clone(),
                self.sort,
                self.browse.scope.clone(),
                self.scan_picks(),
                self.show_hidden_folders,
            ));
        }
    }

    fn open_file(&mut self, path: PathBuf) {
        self.open_file_with_transition(path, TransitionStyle::Instant, true);
    }

    fn open_file_with_transition(&mut self, path: PathBuf, style: TransitionStyle, forward: bool) {
        if self.file.as_ref() == Some(&path) && self.picture.is_some() {
            return;
        }
        if !self.guard_edits(Destination::Image(path.clone(), style, forward)) {
            self.load_file(path, style, forward);
        }
    }

    fn load_file(&mut self, path: PathBuf, style: TransitionStyle, forward: bool) {
        #[cfg(mac_app_store)]
        self.store.access.restore(crate::archive::source(&path));
        if let Some(show) = &mut self.slideshow {
            show.advance_at = None;
            show.slide = Default::default();
        }
        self.hold_picture(style, forward);
        if self.browse.scope.active() && !self.scope_has(&path) {
            self.browse.scope = Default::default();
            if let Some(parent) = path.parent() {
                self.index_folder(parent.to_owned());
            }
        }
        if let Some(parent) = path.parent()
            && self.browse.scope.selection.is_none()
            && !self.browse.scope.all_picks
            && self.folder.as_deref() != Some(parent)
        {
            self.index_folder(parent.to_owned());
        }
        self.preview_folder_image = false;
        self.boundary_hint = None;
        self.file = Some(path.clone());
        self.picture = None;
        self.clear_image_edits();
        self.loading = true;
        self.browse.loading_since = Some(Instant::now());
        self.browse.download = None;
        self.focus_folder_file = true;
        self.focus_strip = true;
        self.status = tr("Opening image…").into();
        let locked = self.canvas.locked(self.keep_position);
        self.canvas = Canvas::default();
        if let Some(reference) = &self.reference {
            self.canvas.sync_view(&reference.canvas);
        } else if self.lock_zoom && self.slideshow.is_none() {
            self.canvas = locked;
        }
        self.image_request = self.image_request.wrapping_add(1);
        self.clear_info();
        self.tools.review.done = false;
        self.reset_view_feedback();
        self.preload_forward = forward;
        self.nearby.submit(Vec::new());
        self.decode.submit(ImageRequest::Open(
            self.image_request,
            path,
            self.textures.iter().map(Arc::downgrade).collect(),
        ));
        if self.info.visible || self.tools.info {
            self.read_info();
        } else {
            self.request_slide_date();
        }
    }

    fn clear_info(&mut self) {
        self.info.overlay = None;
        self.info.loaded = None;
        self.info.draft = None;
        self.info.error = None;
    }

    fn read_info(&self) {
        if let Some(path) = &self.file {
            let full = self.info.visible || self.info.draft.is_some() || !self.tools.info;
            self.details
                .submit((self.image_request, path.clone(), full));
        }
    }

    fn toggle_info(&mut self) {
        self.set_info_visible(!self.info.visible);
    }

    fn set_info_visible(&mut self, visible: bool) {
        if self.info.visible == visible {
            return;
        }
        self.info.visible = visible;
        if visible {
            self.discover_local();
        }
        if visible && self.info.loaded.is_none() {
            self.read_info();
        }
        self.persist_settings();
    }

    fn strip_visible(&self) -> bool {
        if self.layout == Layout::Filmstrip {
            self.browser
        } else {
            self.strip
        }
    }

    fn toggle_strip(&mut self) {
        if self.layout == Layout::Filmstrip {
            self.set_browser_visible(!self.browser);
        } else {
            self.strip = !self.strip;
            self.focus_strip = true;
            self.persist_settings();
        }
    }

    fn quick_strip(&mut self, ui: &mut egui::Ui) {
        let first = self.entries.partition_point(|entry| entry.directory);
        let focus = std::mem::take(&mut self.focus_strip)
            .then(|| self.current_index().unwrap_or(first).saturating_sub(first));
        let result = gallery::filmstrip(
            ui,
            &self.entries[first..],
            self.file.as_deref(),
            &self.thumbnails,
            gallery::Marks {
                selection: Some((&self.browse.panel_selection, first)),
                picks: &self.browse.picks,
                rejected: &self.tools.review.rejects,
            },
            focus,
            self.thumbnail_size.scale(),
        );
        self.request_thumbnails(result.missing);
        if let Some((index, response)) = result.context {
            self.panel_thumbnail_menu(&response, first + index);
            return;
        }
        if let Some(hover) = result.hovered_image {
            self.tools.hover_photo = Some(hover);
        }
        if let Some((path, _)) = result.selected
            && !self.can_peek(ui.ctx())
        {
            if let Some(index) = result.clicked_index
                && self.pick_row(first + index, false, ui.input(|i| i.modifiers))
            {
                return;
            }
            self.open_thumbnail(path, result.origin);
        }
    }

    fn set_browser_visible(&mut self, visible: bool) {
        if self.browser == visible {
            return;
        }
        self.browser = visible;
        self.focus_folder_file = true;
        self.focus_strip = true;
        if self.tools.borderless.is_none() && !self.layout.uses_floating_browser() {
            self.folder_preference = Some(visible);
            self.persist_settings();
        }
    }

    fn change_layout(&mut self, ctx: &egui::Context, layout: Layout) {
        self.layout = layout;
        crate::theme::apply(ctx, layout);
        self.browser = layout.initial_folder_visibility(self.folder_preference);
        self.focus_folder_file = true;
        self.focus_strip = true;
        self.persist_settings();
    }

    fn persist_settings(&mut self) {
        let preferences = Preferences {
            layout: self.layout,
            appearance: self.appearance,
            folder: self.folder_preference,
            folder_covers: self.favourites.covers,
            show_hidden_folders: self.show_hidden_folders,
            favourites_collapsed: self.favourites.collapsed,
            image_info: self
                .tools
                .borderless
                .map_or(self.info.visible, |(_, info)| info),
            strip: self.strip,
            language: crate::i18n::current(),
            loop_browsing: self.loop_browsing,
            lock_zoom: self.lock_zoom,
            keep_position: self.keep_position,
            magnifier_percent: self.tools.magnifier.options.percent,
            magnifier_size: self.tools.magnifier.options.size,
            magnifier_grid: self.tools.magnifier.options.grid,
            thumbnail_size: self.thumbnail_size,
            browse_transition: self.browse_transition,
            slideshow: self.slideshow_defaults,
        };
        if let Err(error) = preferences.save() {
            self.report(Err(format!("Could not save settings: {error}")));
        }
    }

    fn pick(&mut self, kind: PickKind) {
        match kind {
            PickKind::EditOpen => self.project_picker(false),
            PickKind::EditSave => self.project_picker(true),
            PickKind::EditFolder => {
                let path = self.edit_folder();
                #[cfg(mac_app_store)]
                self.store.access.restore(&path);
                self.pick_in(kind, Some(&path));
            }
            _ => self.pick_in(kind, None),
        }
    }

    fn pick_in(&mut self, kind: PickKind, destination: Option<&Path>) {
        if self.picker.is_some() {
            return;
        }
        let mut dialog = rfd::AsyncFileDialog::new();
        if let Some(folder) = destination.or(self.folder.as_deref()) {
            dialog = dialog.set_directory(if crate::archive::is_archive(folder) {
                folder.parent().unwrap_or(folder)
            } else {
                folder
            });
        }
        let project = matches!(kind, PickKind::CollageOpen);
        let archive = matches!(kind, PickKind::Archive);
        let insert = matches!(kind, PickKind::InsertFile);
        let replace = matches!(kind, PickKind::CollageReplace);
        let image = kind.images_only();
        if image {
            dialog = dialog.add_filter(crate::i18n::native("Images"), decode::EXTENSIONS);
        }
        let folder_title = if matches!(kind, PickKind::EditFolder) {
            "Choose edit folder…"
        } else if matches!(
            kind,
            PickKind::Destination
                | PickKind::Batch
                | PickKind::PrivacyCopies
                | PickKind::CropFolder
                | PickKind::FrameFolder(_)
        ) {
            "Choose destination folder"
        } else {
            "Open image folder"
        };
        #[cfg(mac_app_store)]
        let folder_title = if let PickKind::Access(folder, ..) = &kind {
            dialog = dialog.set_directory(folder);
            "Allow folder access"
        } else {
            folder_title
        };
        let file = Box::pin(async move {
            let handle = if project {
                dialog
                    .set_title(crate::i18n::native(collage::OPEN_PROJECT))
                    .add_filter("Seyir", &["seyir"])
                    .pick_file()
                    .await
                    .map(|f| vec![f])
            } else if archive {
                dialog
                    .set_title(crate::i18n::native("Open ZIP…"))
                    .add_filter("ZIP / CBZ", &["zip", "cbz"])
                    .pick_file()
                    .await
                    .map(|f| vec![f])
            } else if insert {
                dialog
                    .set_title(crate::i18n::native("Insert from file…"))
                    .pick_file()
                    .await
                    .map(|f| vec![f])
            } else if replace {
                dialog
                    .set_title(crate::i18n::native("Replace photo…"))
                    .pick_file()
                    .await
                    .map(|f| vec![f])
            } else if image {
                dialog
                    .set_title(crate::i18n::native("Open image"))
                    .pick_files()
                    .await
            } else {
                dialog
                    .set_title(crate::i18n::native(folder_title))
                    .pick_folder()
                    .await
                    .map(|f| vec![f])
            };
            handle.map(|files| {
                files
                    .into_iter()
                    .map(|h| h.path().to_owned())
                    .collect::<Vec<_>>()
            })
        });
        self.picker = Some(Picker { kind, file });
    }

    fn poll_picker(&mut self, ctx: &egui::Context) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        let wake = Waker::from(Arc::new(Repaint(ctx.clone())));
        if let Poll::Ready(path) = picker.file.as_mut().poll(&mut Context::from_waker(&wake)) {
            let kind = self.picker.take().expect("active picker").kind;
            // A native dialog may allow a typed filename outside its filter.
            let path = path.map(|mut paths| {
                if kind.images_only() {
                    paths.retain(|p| image_input(p));
                }
                paths
            });
            if let Some(paths) = path.filter(|p| !p.is_empty()) {
                let path = paths[0].clone();
                match kind {
                    #[cfg(mac_app_store)]
                    PickKind::Access(folder, image, action) => {
                        self.resume_access(ctx, folder, image, action, path);
                    }
                    PickKind::Image | PickKind::Archive => {
                        self.open_input(ctx, paths);
                    }
                    PickKind::Folder => {
                        self.stop_slideshow(ctx);
                        self.open_folder(path);
                    }
                    PickKind::Destination => self.transfer_to_folder(ctx, path),
                    PickKind::CropFolder => self.export_crops(ctx, path),
                    PickKind::FrameFolder(job) => job.start(self, ctx, path),
                    PickKind::SaveAs(image, size, sharing, ext) => {
                        self.save_as(ctx, image, size, sharing, path, ext)
                    }
                    PickKind::EditOpen | PickKind::CollageOpen => self.open_project(ctx, path),
                    PickKind::EditSave => self.save_edit_project(ctx, path),
                    PickKind::EditFolder => self.choose_edit_folder(path),
                    PickKind::CollageFolder => {
                        if let Some(editor) = &mut self.collage {
                            editor.browse_folder(ctx, self.sort, self.show_hidden_folders, path);
                        }
                    }
                    PickKind::CollageProject => {
                        if let Some(editor) = &mut self.collage {
                            editor.save_project(ctx, path);
                        }
                    }
                    PickKind::ReplaceAll => {
                        if let Some(editor) = &mut self.collage {
                            editor.replace_all(paths);
                        }
                    }
                    PickKind::DesignPhotos => {
                        if let Some(editor) = &mut self.collage {
                            editor.duplicate_design(paths);
                        }
                    }
                    PickKind::CollagePhotos(frame) => {
                        if let Some(editor) = &mut self.collage {
                            editor.add(paths, frame);
                        }
                    }
                    PickKind::InsertFile => {
                        self.insert_file(ctx, path);
                    }
                    PickKind::CollageReplace => {
                        if let Some(editor) = &mut self.collage {
                            editor.replace_photo(path);
                        }
                    }
                    PickKind::CollageSave => {
                        if let Some(editor) = &mut self.collage {
                            editor.save(ctx, path);
                        }
                    }
                    PickKind::PrivacyCopies => {
                        if let Some(dialog) = &mut self.privacy {
                            dialog.save_copies(ctx, path);
                        }
                    }
                    PickKind::Batch => {
                        if let Some(batch) = &mut self.batch {
                            batch.start(ctx, path);
                        }
                    }
                }
            } else if matches!(kind, PickKind::SaveAs(..) | PickKind::EditSave) {
                self.cancel_leaving();
            } else if matches!(
                kind,
                PickKind::CollageSave | PickKind::CollageProject | PickKind::CropFolder
            ) {
                self.preview_exit = None;
            }
        }
    }

    fn current_index(&self) -> Option<usize> {
        let path = self.file.as_ref()?;
        // Always validate the hint against the path, including after a refresh,
        // rename, sort or deletion. Sequential navigation stays constant time.
        let matches = |entry: &Entry| !entry.directory && crate::work::same_path(&entry.path, path);
        if let Some(i) = self.index_hint.get() {
            for candidate in [i, i.saturating_add(1), i.saturating_sub(1)] {
                if self.entries.get(candidate).is_some_and(matches) {
                    self.index_hint.set(Some(candidate));
                    return Some(candidate);
                }
            }
        }
        let index = self.entries.iter().position(matches);
        self.index_hint.set(index);
        index
    }

    fn image_position(&self) -> Option<(usize, usize)> {
        if let Some(order) = self.slideshow.as_ref().and_then(Slideshow::playlist) {
            let index = order.iter().position(|p| {
                self.file
                    .as_deref()
                    .is_some_and(|file| crate::work::same_path(p, file))
            })?;
            return Some((index + 1, order.len()));
        }
        let index = self.current_index()?;
        // Both folder sort orders group directories before images.
        let first = self.entries.partition_point(|entry| entry.directory);
        Some((index - first + 1, self.entries.len() - first))
    }

    fn image_label(&self, name: &str) -> String {
        let name = if self.picked() {
            format!("{}  ·  {name}", tr("Picked"))
        } else {
            name.to_owned()
        };
        match self.image_position() {
            Some((position, count)) => format!("{name} · {position} {} {count}", tr("of")),
            None => name.to_owned(),
        }
    }

    fn reset_shuffle(&mut self) {
        let Some(show) = &mut self.slideshow else {
            return;
        };
        show.order.clear();
        if show.current.shuffle {
            if show.selection.is_empty() {
                show.order.extend(
                    self.entries
                        .iter()
                        .filter(|entry| !entry.directory && !entry.online_only)
                        .map(|entry| entry.path.clone()),
                );
            } else {
                show.order.clone_from(&show.selection);
            }
            if let Some(index) = show
                .order
                .iter()
                .position(|p| Some(p) == self.file.as_ref())
            {
                show.order.swap(0, index);
                fastrand::shuffle(&mut show.order[1..]);
            }
        }
        self.prepare_neighbors();
    }

    fn neighbor(&self, forward: bool) -> Option<PathBuf> {
        if self.browse.unavailable.is_some() && self.slideshow.is_none() {
            return None;
        }
        let (position, count) = self.image_position()?;
        let repeat = self
            .slideshow
            .as_ref()
            .map_or(self.loop_browsing, |show| show.current.repeat);
        let playlist = self.slideshow.as_ref().and_then(Slideshow::playlist);
        let mut next = position - 1;
        // Directional browsing must not trigger downloads. A direct click or
        // Open still loads the requested photo, including a placeholder.
        for _ in 1..count {
            next = neighbor_index(next, count, forward, repeat)?;
            if let Some(order) = playlist {
                if !self.thumbnails.online_only(&order[next]) {
                    return Some(order[next].clone());
                }
            } else {
                let entry = &self.entries[self.entries.len() - count + next];
                if !self.cloud_only(entry) {
                    return Some(entry.path.clone());
                }
            }
        }
        None
    }

    fn cloud_only(&self, entry: &Entry) -> bool {
        self.thumbnails.online_only(&entry.path)
            || (entry.online_only && self.thumbnails.texture(&entry.path).is_none())
    }

    fn can_navigate(&self, forward: bool) -> bool {
        #[cfg(mac_app_store)]
        if self.store.denied && self.file.is_some() {
            return self.picker.is_none();
        }
        self.neighbor(forward).is_some()
    }

    fn navigate(&mut self, forward: bool) {
        #[cfg(mac_app_store)]
        if self.store.denied
            && let Some(folder) = &self.folder
        {
            self.request_access(folder.clone(), store_browser::Request::Navigate(forward));
            return;
        }
        if self.tools.review.active {
            self.review_move(forward);
            return;
        }
        if self.browse.unavailable.is_some() && self.slideshow.is_none() {
            self.refresh_folder();
            self.flash_caption("Folder unavailable");
            return;
        }
        if let Some(path) = self.neighbor(forward) {
            self.navigate_to(path, forward);
        } else if self.slideshow.is_none() && self.image_position().is_some() {
            self.boundary_hint = Some(if forward {
                tr("Last image")
            } else {
                tr("First image")
            });
            self.caption_since = Instant::now();
        }
    }

    fn navigate_to(&mut self, path: PathBuf, forward: bool) {
        let style = self.slideshow.as_ref().map_or(
            if self.extras.appearance.smooth && self.browse_transition == TransitionStyle::Instant {
                TransitionStyle::Fade
            } else {
                self.browse_transition
            },
            |show| show.current.transition,
        );
        self.open_file_with_transition(path, style, forward);
    }

    fn open_thumbnail(&mut self, path: PathBuf, origin: Option<egui::Rect>) {
        let token = self.image_request;
        self.browse_image(path);
        if self.image_request != token
            && self.transition.is_none()
            && let Some(origin) = origin
        {
            self.canvas.enter_from(origin)
        }
    }
    fn browse_image(&mut self, path: PathBuf) {
        let forward = self.current_index().is_none_or(|index| {
            self.entries[index + 1..]
                .iter()
                .any(|entry| entry.path == path)
        });
        self.navigate_to(path, forward);
    }

    fn preload_order(&self) -> Vec<PathBuf> {
        let Some((position, count)) = self.image_position() else {
            return Vec::new();
        };
        let repeat = self
            .slideshow
            .as_ref()
            .map_or(self.loop_browsing, |s| s.current.repeat);
        let order = self.slideshow.as_ref().and_then(Slideshow::playlist);
        let current = position - 1;
        let mut indices = Vec::with_capacity(3);
        let forward = self.preload_forward;
        let mut index = current;
        for direction in [forward, forward, !forward] {
            // Prefer the next frame. Retain one step back for a quick reversal.
            let from = if direction == forward { index } else { current };
            if let Some(next) = neighbor_index(from, count, direction, repeat) {
                if direction == forward {
                    index = next;
                }
                if next != current && !indices.contains(&next) {
                    indices.push(next);
                }
            }
        }
        indices
            .into_iter()
            .map(|i| {
                order.map_or_else(
                    || self.entries[self.entries.len() - count + i].path.clone(),
                    |paths| paths[i].clone(),
                )
            })
            .collect()
    }

    fn prepare_neighbors(&self) {
        if !self.loading && self.picture.is_some() && self.browse.unavailable.is_none() {
            self.nearby.submit(self.preload_order());
        }
    }

    fn has_slideshow_images(&self) -> bool {
        self.picture.is_some() && self.image_position().is_some_and(|(_, count)| count > 1)
    }

    fn start_slideshow(&mut self, ctx: &egui::Context) {
        self.tools.split = None;
        self.end_review();
        if self.slideshow.is_some() || !self.has_slideshow_images() {
            return;
        }
        let selection = if self
            .entries
            .iter()
            .any(|e| !e.directory && self.cloud_only(e))
        {
            let local: Vec<_> = self
                .entries
                .iter()
                .filter(|e| !e.directory && !self.cloud_only(e))
                .map(|e| e.path.clone())
                .collect();
            if local.len() < 2 {
                self.flash_caption("Not enough offline photos");
                return;
            }
            local
        } else {
            Vec::new()
        };
        self.begin_slideshow(ctx, selection);
    }

    fn play_selection(&mut self, ctx: &egui::Context, mut paths: Vec<PathBuf>) {
        let cloud: std::collections::HashSet<_> = self
            .entries
            .iter()
            .filter(|e| self.cloud_only(e))
            .map(|e| &e.path)
            .collect();
        paths.retain(|p| !cloud.contains(p) && !self.thumbnails.online_only(p));
        if paths.len() < 2 {
            self.flash_caption("Not enough offline photos");
            return;
        }
        self.tools.grid = None;
        self.tools.split = None;
        self.end_review();
        self.reference = None;
        self.load_file(paths[0].clone(), TransitionStyle::Instant, true);
        self.begin_slideshow(ctx, paths);
    }

    fn begin_slideshow(&mut self, ctx: &egui::Context, selection: Vec<PathBuf>) {
        let restore_window = ctx.input(|input| input.viewport().fullscreen != Some(true));
        self.reference = None;
        self.slideshow = Some(Slideshow {
            slide: Default::default(),
            controls: Default::default(),
            current: self.slideshow_defaults,
            paused: false,
            advance_at: None,
            restore_window,
            selection,
            order: Vec::new(),
        });
        self.reset_shuffle();
        self.request_slide_date();
        self.transition = None;
        self.canvas.fit();
        if restore_window {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        }
        ctx.request_repaint();
    }

    fn stop_slideshow(&mut self, ctx: &egui::Context) {
        if let Some(show) = self.slideshow.take() {
            self.canvas.slide_motion = None;
            self.transition = None;
            if show.restore_window {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            ctx.request_repaint();
        }
    }

    fn tick_slideshow(&mut self, ctx: &egui::Context) {
        let Some(show) = &mut self.slideshow else {
            return;
        };
        if self.pending_leave.is_some()
            || self.saving_image
            || self.info.saving
            || self.shortcuts_open
            || self.about.is_some()
            || show.paused
            || self.loading
            || self.picker.is_some()
            || self.settings_open
            || self.export.is_some()
            || self.save_confirmation.is_some()
            || self.editing_image
            || self.printing
            || egui::Popup::is_any_open(ctx)
        {
            show.advance_at = None;
            return;
        }
        let now = ctx.input(|input| input.time);
        let due = *show
            .advance_at
            .get_or_insert(now + f64::from(show.current.seconds));
        if due > now {
            ctx.request_repaint_after(Duration::from_secs_f64(due - now));
            return;
        }
        if let Some(path) = self.neighbor(true) {
            self.navigate_to(path, true);
        } else if let Some(show) = &mut self.slideshow {
            show.paused = true;
            show.advance_at = None;
        }
    }

    fn slideshow_bar(&mut self, ui: &mut egui::Ui) {
        let progress = self.image_position();
        let (can_previous, can_next) = (
            self.neighbor(false).is_some(),
            self.neighbor(true).is_some(),
        );
        let Some(show) = &mut self.slideshow else {
            return;
        };
        let shuffle = show.current.shuffle;
        let date = show.current.presentation.date;
        let mut direction = None;
        let mut stop = false;
        let mut toggle_play = false;
        ui.spacing_mut().interact_size.y = ActionButton::height(ui.ctx());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            if let Some((index, count)) = progress {
                ui.add_space(6.);
                ui.label(
                    RichText::new(format!("{index} / {count}"))
                        .strong()
                        .size(14.),
                );
                ui.add_space(6.);
                ui.separator();
            }
            if ui
                .add_enabled(
                    can_previous,
                    ActionButton::new(Glyph::Previous, "Previous image")
                        .compact(true)
                        .quiet()
                        .key("←"),
                )
                .clicked()
            {
                direction = Some(false);
            }
            let (icon, action) = if !show.paused {
                (Glyph::Pause, "Pause")
            } else if !show.current.repeat && !can_next {
                (Glyph::Refresh, "Replay")
            } else {
                (Glyph::Play, "Play")
            };
            toggle_play = ui
                .add(
                    ActionButton::new(icon, action)
                        .compact(true)
                        .primary()
                        .key(tr("Space")),
                )
                .clicked();
            if ui
                .add_enabled(
                    can_next,
                    ActionButton::new(Glyph::Next, "Next image")
                        .compact(true)
                        .quiet()
                        .key("→"),
                )
                .clicked()
            {
                direction = Some(true);
            }
            ui.separator();
            let settings = ui.add(
                ActionButton::new(Glyph::Settings, "Slideshow")
                    .compact(true)
                    .quiet(),
            );
            let before = show.current;
            egui::Popup::from_toggle_button_response(&settings)
                .align(egui::RectAlign::TOP_END)
                .gap(14.)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .frame(crate::theme::floating(ui.ctx()).inner_margin(14))
                .show(|ui| {
                    ui.set_width(284.);
                    ui.spacing_mut().item_spacing.y = 9.;
                    ui.strong(tr("Slideshow"));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Interval"));
                        ui.add(
                            egui::DragValue::new(&mut show.current.seconds)
                                .range(1..=60)
                                .suffix(" s"),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut show.current.repeat, tr("Loop"));
                        ui.checkbox(&mut show.current.shuffle, tr("Shuffle"));
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Transition"));
                        transition_picker(
                            ui,
                            "current-slideshow-transition",
                            &mut show.current.transition,
                        );
                    });
                    ui.separator();
                    ui.strong(tr("Appearance"));
                    slideshow::options(ui, &mut show.current.presentation);
                });
            if show.current != before {
                show.advance_at = None;
            }
            stop = ui
                .add(
                    ActionButton::new(Glyph::Close, "End Show")
                        .compact(true)
                        .quiet()
                        .key("Esc"),
                )
                .clicked();
        });
        let enable_date = !date && show.current.presentation.date;
        if shuffle != show.current.shuffle {
            self.reset_shuffle();
        }
        if enable_date {
            self.request_slide_date();
        }
        if let Some(forward) = direction {
            self.navigate(forward);
        }
        if toggle_play {
            self.toggle_slideshow_pause();
        }
        if stop {
            self.stop_slideshow(ui.ctx());
        }
    }

    fn toggle_slideshow_pause(&mut self) {
        let can_next = self.neighbor(true).is_some();
        let Some(show) = &mut self.slideshow else {
            return;
        };
        let replay = show.paused && !show.current.repeat && !can_next;
        show.paused = !show.paused;
        show.advance_at = None;
        if replay && let Some(path) = self.edge_path(false) {
            self.navigate_to(path, true);
        }
    }

    fn copy_for_sharing(&mut self, ctx: &egui::Context) {
        if let Some(image) = self.output_image() {
            let size = output::Sharing::preset(
                2048,
                canvas::oriented_size(image.source.pixels.dimensions(), image.angle),
            );
            self.copy_image(ctx, image, size, false);
        }
    }

    fn copy(&mut self, ctx: &egui::Context, show_bediz: bool) {
        if let Some(image) = self.output_image() {
            self.copy_image(ctx, image, Size::Original, show_bediz);
        }
    }

    fn copy_image(
        &mut self,
        ctx: &egui::Context,
        image: ExportImage,
        size: Size,
        show_bediz: bool,
    ) {
        if self.copying {
            return;
        }
        let post = post(self.sender.clone(), ctx.clone());
        self.copying = true;
        std::thread::spawn(move || {
            post(Reply::Pixels(
                output::render(&image.source.pixels, image.angle, size),
                show_bediz,
            ))
        });
    }

    fn output_image(&self) -> Option<ExportImage> {
        Some(ExportImage {
            path: self.file.clone().unwrap_or_default(),
            source: self.picture.as_ref()?.0.clone(),
            original: self.original.clone()?,
            angle: self.canvas.angle,
        })
    }

    fn print_image(&mut self, ctx: &egui::Context) {
        if self.printing {
            return;
        }
        if let Some(image) = self.output_image() {
            self.printing = true;
            let post = post(self.sender.clone(), ctx.clone());
            std::thread::spawn(move || {
                let result = canvas::oriented_pixels(&image.source.pixels, image.angle);
                post(Reply::Printable(result, path_name(&image.path)));
            });
        }
    }

    fn can_save_image(&self) -> bool {
        self.picture.is_some()
            && !self.in_archive()
            && self.animation.is_none()
            && (self.canvas.angle != 0. || self.has_pixel_edits())
            && !self.editing_image
            && !self.saving_image
            && !self.info.saving
            && self
                .file
                .as_deref()
                .and_then(output::Format::from_path)
                .is_some()
    }

    fn confirm_save_image(&mut self) {
        if self.file.is_none() && self.edit_project.is_some() && self.can_save_project() {
            self.pick(PickKind::EditSave);
        } else if self.pasted() {
            self.open_export(ExportKind::SaveAs);
        } else if self.can_save_image() {
            self.save_confirmation = self.output_image();
        }
    }

    fn open_export(&mut self, kind: ExportKind) {
        let busy = match kind {
            ExportKind::Resize => !self.can_transform_image(),
            ExportKind::Copy => self.copying,
            ExportKind::SaveAs => self.saving_image || self.picker.is_some(),
        };
        if !busy && let (Some(image), Some((_, texture))) = (self.output_image(), &self.picture) {
            self.export = Some(ExportOptions {
                destination: sharing::ExportFolder::default(),
                proof: None,
                ext: "png",
                kind,
                texture: texture.clone(),
                resize: None,
                image,
                size: Size::Original,
                sharing: Default::default(),
            });
        }
    }

    fn pick_export_path(&mut self, image: ExportImage, size: Size, sharing: output::Sharing) {
        self.export_dialog(image, size, sharing, "png", None);
    }
    fn export_dialog(
        &mut self,
        image: ExportImage,
        size: Size,
        sharing: output::Sharing,
        ext: &'static str,
        destination: Option<&Path>,
    ) {
        let ext = if sharing.target_kb.is_some() {
            "jpg"
        } else {
            ext
        };
        let folder = destination.or_else(|| crate::archive::source(&image.path).parent());
        let edited = !Arc::ptr_eq(&image.source, &image.original) || image.angle != 0.;
        let name = sharing::suggest_name(&image.path, folder, ext, edited, size);
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title(crate::i18n::native("Save image as"))
            .set_file_name(name);
        dialog = if sharing.target_kb.is_some() {
            dialog.add_filter("JPEG", &["jpg", "jpeg"])
        } else {
            dialog.add_filter("Images (PNG, JPEG, WebP)", &["png", "jpg", "jpeg", "webp"])
        };
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        let file = Box::pin(async move {
            dialog
                .save_file()
                .await
                .map(|file| vec![file.path().to_owned()])
        });
        self.picker = Some(Picker {
            kind: PickKind::SaveAs(image, size, sharing, ext),
            file,
        });
    }

    fn save_as(
        &mut self,
        ctx: &egui::Context,
        image: ExportImage,
        size: Size,
        sharing: output::Sharing,
        mut target: PathBuf,
        ext: &'static str,
    ) {
        // A path with an inferred extension was never confirmed for overwrite.
        let replace = target.extension().is_some() && target.exists();
        if target.extension().is_none() {
            target.set_extension(ext);
        }
        let original = crate::archive::source(&image.path);
        let token = self.image_request;
        let pasted = image.path.as_os_str().is_empty();
        let assign_export = pasted && self.edit_project.is_none();
        let sharing = output::Sharing {
            keep_metadata: !pasted && sharing.keep_metadata,
            ..sharing
        };
        if original == target
            || (replace
                && target
                    .canonicalize()
                    .ok()
                    .is_some_and(|path| original.canonicalize().ok() == Some(path)))
        {
            self.report(Err("Choose a new filename for the exported image.".into()));
            return;
        }
        self.saving_image = true;
        self.extras.pending_export = Some((size, sharing));
        let post = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = sharing
                .export(
                    &target,
                    &image.source.pixels,
                    image.angle,
                    size,
                    replace,
                    (&image.path, &image.original.pixels),
                )
                .map(|_| target);
            if assign_export && size == Size::Original && sharing.target_kb.is_none() {
                post(Reply::SavedPaste(token, result));
            } else {
                post(Reply::SavedImage(result, false));
            }
        });
    }

    fn export_options(&mut self, ctx: &egui::Context) {
        let confirming = self.confirming_preview();
        let Some(options) = &mut self.export else {
            return;
        };
        let key = match options.kind {
            ExportKind::Resize => "floating-resize.json",
            ExportKind::Copy => "floating-copy.json",
            ExportKind::SaveAs => "floating-export.json",
        };
        let anchor = panel_memory::Movable::new(ctx, key);
        let response = egui::Modal::new(egui::Id::new("seyir-export-options"))
            .area(anchor.area("seyir-export-options"))
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                let submit = options.show(ui, self.favourites.folders());
                anchor.handle(ui);
                submit
            });
        anchor.remember(ctx, response.response.rect);
        let close = response.should_close();
        if close && options.proof.take().is_some() {
            return;
        }
        if confirming || (!response.inner && close) {
            if !matches!(options.kind, ExportKind::Resize) {
                self.export = None;
                return;
            }
            let image = &options.image;
            let current = canvas::oriented_size(image.source.pixels.dimensions(), image.angle);
            let result =
                output::preview_dimensions(&image.source.pixels, image.angle, options.size);
            let changed = match &result {
                Ok(dims) => *dims != current,
                Err(_) => options.size != Size::Original,
            };
            if !self.confirm_preview_exit(ctx, "Resize Image", changed, result.is_ok()) {
                return;
            }
        } else if !options.destination.confirm(ctx, response.inner) {
            return;
        }
        let options = self.export.take().expect("open output options");
        match options.kind {
            ExportKind::Resize => self.resize_image(ctx, options.image, options.size),
            ExportKind::Copy => self.copy_image(ctx, options.image, options.size, false),
            ExportKind::SaveAs => self.export_dialog(
                options.image,
                options.size,
                options.sharing,
                options.ext,
                options.destination.path.as_deref(),
            ),
        }
    }

    fn save_original_prompt(&mut self, ctx: &egui::Context) {
        use panel_ui::{dialog_button, dialog_title};
        let Some(image) = &self.save_confirmation else {
            return;
        };
        let response = egui::Modal::new(egui::Id::new("seyir-save-original"))
            .frame(crate::theme::floating(ctx).inner_margin(egui::Margin::same(18)))
            .show(ctx, |ui| {
                ui.set_width(328.);
                dialog_title(ui, Glyph::Save, "Save Image", Some(&path_name(&image.path)));
                ui.add_space(10.);
                crate::i18n::paragraph(ui, "Apply the displayed edits to the original image?", false);
                crate::i18n::paragraph(ui, "Seyir will re-encode the original file. Some format-specific metadata may be lost.", true);
                ui.add_space(12.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let save = dialog_button(ui, Glyph::Save, "Replace Original", true).clicked();
                    if dialog_button(ui, Glyph::Close, "Cancel", false).clicked() {
                        ui.close();
                    }
                    save
                }).inner
            });
        if response.inner {
            let image = self
                .save_confirmation
                .take()
                .expect("open save confirmation");
            self.write_original(ctx, image);
        } else if response.should_close() {
            self.save_confirmation = None;
        }
    }

    fn write_original(&mut self, ctx: &egui::Context, image: ExportImage) {
        self.saving_image = true;
        let post = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = output::save_original(
                &image.path,
                &image.original.pixels,
                &image.source.pixels,
                image.angle,
            )
            .map(|_| image.path);
            post(Reply::SavedImage(result, true));
        });
    }

    fn edit(&mut self, ctx: &egui::Context, rendered_copy: bool) {
        let path = self.file.clone().unwrap_or_default();
        let rendered_copy = rendered_copy || self.pasted();
        let Some((source, _)) = &self.picture else {
            return;
        };
        let source = source.clone();
        let rendered_copy = rendered_copy || self.has_pixel_edits();
        let angle = self.canvas.angle;
        let post = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = (|| {
                let bediz = bediz::detect().ok_or("Bediz is no longer installed.")?;
                let path = if rendered_copy {
                    let image = canvas::oriented_pixels(&source.pixels, angle)?;
                    let mut copy = tempfile::Builder::new()
                        .prefix("Seyir-")
                        .suffix(".png")
                        .tempfile()
                        .map_err(|e| format!("Cannot start the PNG copy: {e}"))?;
                    image
                        .write_to(copy.as_file_mut(), image::ImageFormat::Png)
                        .map_err(|e| format!("Cannot write the PNG copy: {e}"))?;
                    let (_, path) = copy
                        .keep()
                        .map_err(|e| format!("Cannot keep the PNG copy: {e}"))?;
                    path
                } else {
                    path
                };
                bediz.open(&path)?;
                Ok("Sent to Bediz.".into())
            })();
            post(Reply::Sent(result));
        });
    }

    fn image_dialog_open(&self) -> bool {
        self.external.confirming()
            || self.tools.search.is_some()
            || self.tools.number.is_some()
            || self.tools.board.is_some()
            || self.tools.inspection.is_some()
            || self.tools.recents
            || self.pending_leave.is_some()
            || self.local.pending_delete.is_some()
            || self.organizer.is_some()
            || self.browse.sets.open
            || self.tool_dialog()
            || self.shortcuts_open
            || self.about.is_some()
            || self.folder_find.is_some()
            || self.browse.draft.is_some()
            || self.batch.is_some()
            || self.privacy.is_some()
            || self.collage.is_some()
            || self.file_controls.modal_open()
            || self.picker.is_some()
            || self.export.is_some()
            || self.save_confirmation.is_some()
            || self.crop.is_some()
            || self.perspective.is_some()
            || self.paste_open()
            || self.history_open()
            || self.applying_areas()
    }

    fn history_shortcut(ctx: &egui::Context) -> Option<crate::chrome::EditAction> {
        ctx.input_mut(|input| {
            let consume = |input: &mut egui::InputState, modifiers, key| {
                input.consume_key(egui::Modifiers::COMMAND | modifiers, key)
                    || input.consume_key(egui::Modifiers::CTRL | modifiers, key)
            };
            if consume(input, egui::Modifiers::SHIFT, egui::Key::Z)
                || consume(input, egui::Modifiers::NONE, egui::Key::Y)
            {
                Some(crate::chrome::EditAction::Redo)
            } else if consume(input, egui::Modifiers::NONE, egui::Key::Z) {
                Some(crate::chrome::EditAction::Undo)
            } else {
                None
            }
        })
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        self.finish_tool_keys(ctx);
        if self.area_history_available(ctx)
            && !native_menu::text_focused(ctx)
            && let Some(action) = Self::history_shortcut(ctx)
        {
            self.apply_image_edit(ctx, action);
            return;
        }
        if self.can_paste_into_area()
            && Self::area_clipboard_shortcut_allowed(ctx)
            && Self::paste_requested(ctx)
        {
            egui::Popup::close_id(ctx, crate::crop::CropSelection::selection_menu_id());
            self.paste_image(ctx);
            return;
        }
        if self.image_dialog_open() {
            return;
        }
        let focused = ctx.memory(|memory| memory.focused());
        let text_focused = native_menu::text_focused(ctx);
        if !self.settings_open
            && !text_focused
            && self.tools.grid.is_none()
            && self.slideshow.is_none()
            && egui::Popup::is_any_open(ctx)
        {
            self.dismiss_menu_for_shortcut(ctx);
        }
        if !self.settings_open
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F1))
        {
            self.shortcuts_open = true;
            return;
        }
        if !self.settings_open
            && !text_focused
            && self.tools.grid.is_none()
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K))
        {
            self.tools.search = Some(Default::default());
            return;
        }
        if self.tools.grid.is_some() && text_focused {
            return;
        }
        if !self.settings_open
            && !text_focused
            && !egui::Popup::is_any_open(ctx)
            && self.slideshow.is_none()
        {
            if self.tools.grid.is_none()
                && let Some(forward) = ctx.input_mut(|i| {
                    [(egui::Key::ArrowLeft, false), (egui::Key::ArrowRight, true)]
                        .into_iter()
                        .find_map(|(key, f)| i.consume_key(egui::Modifiers::ALT, key).then_some(f))
                })
            {
                self.travel(forward);
                return;
            }
            if self.extra_keys(ctx) {
                return;
            }
            if ctx.input(|i| {
                i.events.iter().any(|event| {
                    matches!(event, egui::Event::Key {
                        key, pressed: true, repeat: false, modifiers, ..
                    } if *key==self.bindings.key(egui::Key::P) && modifiers.is_none())
                })
            }) {
                self.toggle_pick();
                return;
            }
            if ctx.input(|i| {
                i.viewport().fullscreen != Some(true)
                    && i.events.iter().any(|e| {
                        matches!(e, egui::Event::Key {
                    key, pressed: true, repeat: false, modifiers, ..
                } if *key==self.bindings.key(egui::Key::T) && modifiers.is_none())
                    })
            }) {
                self.toggle_strip();
                return;
            }
            if self.reference.is_some()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                self.reference = None;
                return;
            }
            if ctx.input(|i| {
                i.events.iter().any(|event| {
                    matches!(event, egui::Event::Key {
                key, pressed: true, repeat: false, modifiers, ..
            } if *key==self.bindings.key(egui::Key::C) && modifiers.is_none())
                })
            }) {
                self.toggle_comparison();
                return;
            }
            if self.tools.hover_photo.as_ref().is_some_and(|(_, rect)| {
                ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| rect.contains(p)))
            }) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space))
            {
                return;
            }
            if self.animation.is_some()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space))
            {
                self.toggle_animation();
                return;
            }
        }
        if !self.settings_open
            && !text_focused
            && self.slideshow.is_none()
            && !egui::Popup::is_any_open(ctx)
            && ctx.input(|i| {
                i.modifiers.is_none()
                    && i.events.iter().any(|event| {
                        matches!(event, egui::Event::Key {
                        key,
                        pressed: true,
                        repeat: false,
                        modifiers,
                        ..
                    } if *key==self.bindings.key(egui::Key::Z) && modifiers.is_none())
                    })
            })
        {
            self.toggle_zoom_lock();
            return;
        }
        if !self.settings_open
            && !text_focused
            && self.can_transform_image()
            && let Some(action) = Self::history_shortcut(ctx)
        {
            self.apply_image_edit(ctx, action);
            return;
        }
        if !self.settings_open
            && !text_focused
            && !egui::Popup::is_any_open(ctx)
            && self.can_find_in_folder()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::F))
        {
            self.start_folder_find();
            return;
        }
        let fullscreen = ctx.input(|input| input.viewport().fullscreen == Some(true));
        let pressed = |key| ctx.input(|input| input.key_pressed(key));
        let settings_shortcut =
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Comma);
        if ctx.input_mut(|input| input.consume_shortcut(&settings_shortcut)) {
            self.settings_open = !self.settings_open;
            return;
        }
        if self.settings_open {
            return;
        }
        if text_focused || egui::Popup::is_any_open(ctx) {
            return;
        }
        if let Some(show) = &self.slideshow {
            if pressed(egui::Key::Escape) {
                self.stop_slideshow(ctx);
            } else if pressed(egui::Key::Space)
                && (focused.is_none() || focused == show.controls.canvas)
            {
                self.toggle_slideshow_pause();
            } else {
                self.browse_with_arrows(ctx);
            }
            return;
        }
        if fullscreen && pressed(egui::Key::Escape) {
            self.toggle_fullscreen(ctx);
            return;
        }
        let command = |key| {
            ctx.input_mut(|input| {
                input.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, key))
            })
        };
        if self.can_paste() && Self::paste_requested(ctx) {
            self.paste_image(ctx);
            return;
        }
        if command(egui::Key::O) {
            self.pick(PickKind::Image);
        }
        if command(egui::Key::P) {
            self.print_image(ctx);
        }
        let save_as = egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::S,
        );
        if ctx.input_mut(|input| input.consume_shortcut(&save_as)) {
            self.open_export(ExportKind::SaveAs);
        } else if command(egui::Key::S) {
            self.confirm_save_image();
        }
        self.browse_with_arrows(ctx);
        if pressed(egui::Key::Plus) || pressed(egui::Key::Equals) {
            self.canvas.step_zoom(1.25);
        }
        if pressed(egui::Key::Minus) {
            self.canvas.step_zoom(0.8);
        }
        if pressed(egui::Key::Num0) {
            self.canvas.fit();
        }
        if pressed(egui::Key::Num1) {
            self.canvas.set_zoom(1.0);
        }
        if ctx.input(|input| {
            input.events.contains(&egui::Event::Copy)
                || (input.key_pressed(egui::Key::C) && input.modifiers.command)
        }) {
            self.copy(ctx, false);
        }
        if pressed(egui::Key::F11) {
            self.toggle_fullscreen(ctx);
        }
    }

    fn folder_list_visible(&self, ctx: &egui::Context) -> bool {
        self.browser
            && self.folder.is_some()
            && (self.layout == Layout::Filmstrip || self.favourites.folder_list_visible())
            && self.tools.grid.is_none()
            && !self.tools.review.active
            && self.slideshow.is_none()
            && !ctx.input(|i| i.viewport().fullscreen == Some(true))
    }

    fn browse_with_arrows(&mut self, ctx: &egui::Context) {
        if self.folder_list_visible(ctx)
            && self.entries.last().is_some_and(|e| !e.directory)
            && let Some(forward) = ctx.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::Key {
                        key: key @ (egui::Key::ArrowUp | egui::Key::ArrowDown),
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.is_none() => Some(*key == egui::Key::ArrowDown),
                    _ => None,
                })
            })
        {
            // Keep egui from also moving focus to an unrelated widget.
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            if self.current_index().is_some() {
                self.navigate(forward);
            } else {
                self.browse_edge(!forward);
            }
            return;
        }
        if ctx.input(|i| {
            i.modifiers.is_none()
                && (i.key_pressed(egui::Key::Home) || i.key_pressed(egui::Key::End))
        }) {
            self.browse_edge(ctx.input(|i| i.key_pressed(egui::Key::End)));
        } else if ctx.input(|input| {
            input.key_pressed(egui::Key::ArrowLeft)
                || input.pointer.button_pressed(egui::PointerButton::Extra1)
        }) {
            self.navigate(false);
        } else if ctx.input(|input| {
            input.key_pressed(egui::Key::ArrowRight)
                || input.pointer.button_pressed(egui::PointerButton::Extra2)
        }) {
            self.navigate(true);
        }
    }

    fn edge_path(&self, last: bool) -> Option<PathBuf> {
        if let Some(order) = self.slideshow.as_ref().and_then(Slideshow::playlist) {
            return if last { order.last() } else { order.first() }.cloned();
        }
        let mut images = self
            .entries
            .iter()
            .filter(|e| !e.directory && !self.cloud_only(e));
        let entry = if last {
            images.next_back()
        } else {
            images.next()
        }?;
        Some(entry.path.clone())
    }

    fn browse_edge(&mut self, last: bool) {
        if let Some(path) = self.edge_path(last) {
            self.navigate_to(path, last);
        }
    }

    fn toggle_zoom_lock(&mut self) {
        self.lock_zoom = !self.lock_zoom;
        self.persist_settings();
        self.boundary_hint = Some(if self.lock_zoom {
            "Zoom locked"
        } else {
            "Zoom unlocked"
        });
        self.caption_since = Instant::now();
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        let full = ctx.input(|input| input.viewport().fullscreen == Some(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
    }

    fn show_shortcuts(&mut self, ctx: &egui::Context) {
        let mac = cfg!(target_os = "macos");
        let command = if mac { "⌘" } else { "Ctrl+" };
        let arrows = if self.folder_list_visible(ctx) {
            "← / →    ↑ / ↓"
        } else {
            "← / →"
        };
        let response = egui::Modal::new("shortcuts".into())
            .frame(crate::theme::floating(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 56.).clamp(260., 360.));
                panel_ui::dialog_heading(ui, tr("Help & tutorials"));
                ui.add_space(8.);
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 136.).max(100.))
                    .show(ui, |ui| {
                        ui.add(egui::Hyperlink::from_label_and_url(
                            tr("Feature Guide"), native_menu::FEATURE_GUIDE_URL,
                        ).open_in_new_tab(true));
                        ui.add_space(6.);
                        for (title, text) in [
                            ("Find a command…", "Type a tool name such as Blur or Resize to open it directly. Use the arrow keys to move through the results and Enter to choose."),
                            ("Adjust Image", "In Edit Area, click the sky with the wand. Refine the edges with the brush, then adjust Light & Color just in the sky."),
                            ("Layers", "Group areas and objects in Applied adjustments. Each keeps its own settings."),
                            ("Edit and save", "Choose File → Saved Edit to keep a local copy of your changes. When you reopen the photo, use the same menu to restore or delete that copy. The original file stays intact."),
                        ] {
                            ui.collapsing(tr(title),|ui|crate::i18n::paragraph(ui,text,false));
                        }
                        ui.add_space(8.);
                        ui.heading(tr("Keyboard Shortcuts"));
                        let section = |ui: &mut egui::Ui, name, items: &[(&str, &str)]| {
                            ui.strong(tr(name));
                            ui.separator();
                            for &(action, keys) in items {
                                ui.horizontal(|ui| {
                                    ui.label(tr(action));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(
                                                    tr(self.bindings.label(keys))
                                                        .replace("Cmd+", command),
                                                )
                                                .strong(),
                                            );
                                        },
                                    );
                                });
                            }
                            ui.add_space(8.);
                        };
                        section(
                            ui,
                            "Browse",
                            &[
                                ("Find a command…", "Cmd+K"),
                                ("Color Picker", "K"),
                                ("Focus check", "H"),
                                ("Open image", "Cmd+O"),
                                ("From Clipboard", "Cmd+V"),
                                ("Find in this folder", "Cmd+F"),
                                ("Previous / next", arrows),
                                ("Toggle filmstrip", "T"),
                                ("Pick", "P"),
                                ("Quick Grid", "G"),
                                ("Select all", "Cmd+A"),
                                ("Clear selection", "Esc"),
                                ("Hold to preview", "Space"),
                                ("Quick Peek", "Q"),
                                ("History", "Alt + ← / →"),
                                ("Smart Review", "R"),
                                ("Reject", "X"),
                                ("Undo Review", "Backspace"),
                                ("Info Overlay", "I"),
                                ("Before & After", "O"),
                                ("Split comparison", "Shift+O"),
                                ("First image", "Home"),
                                ("Last image", "End"),
                                ("Full screen", "F11"),
                                ("Image menu", "Shift+F10"),
                                ("Settings", "Cmd+,"),
                            ],
                        );
                        section(
                            ui,
                            "View",
                            &[
                                ("Fit / actual pixels", "0 / 1"),
                                ("Zoom in / out", "+ / −"),
                                ("Lock zoom while browsing", "Z"),
                                ("Magnifier", "M"),
                                ("Magnify under pointer", "Hold M"),
                                ("Compare side by side", "C"),
                                ("Hold to compare", "B"),
                                ("Exit comparison", "Esc"),
                                ("Play / pause animation", "Space"),
                            ],
                        );
                        section(
                            ui,
                            "Edit and save",
                            &[
                                ("Undo", "Cmd+Z"),
                                ("Redo", if mac { "⌘⇧Z" } else { "Ctrl+Y" }),
                                ("Copy image", "Cmd+C"),
                                ("Save image", "Cmd+S"),
                                ("Save as", "Cmd+Shift+S"),
                                ("Print", "Cmd+P"),
                            ],
                        );
                        section(
                            ui,
                            "Slideshow",
                            &[("Pause / resume", "Space"), ("End Show", "Esc")],
                        );
                    });
                ui.add_space(8.);
                panel_ui::close_footer(ui);
            });
        if response.should_close() {
            self.shortcuts_open = false;
        }
    }

    fn settings(&mut self, ctx: &egui::Context) {
        use panel_ui::{dialog_button, dialog_tab, dialog_title, setting_switch};
        let frame = crate::theme::floating(ctx).inner_margin(egui::Margin::same(16));
        let mut appearance = self.appearance;
        let mut browser = self.browser;
        let mut strip = self.strip;
        let mut language = crate::i18n::current();
        let mut picking_language = false;
        let mut image_info = self.info.visible;
        let mut lock_zoom = self.lock_zoom;
        let mut keep_position = self.keep_position;
        let mut thumbnail_size = self.thumbnail_size;
        let mut loop_browsing = self.loop_browsing;
        let mut browse_transition = self.browse_transition;
        let mut slideshow = self.slideshow_defaults;
        let response = egui::Modal::new(egui::Id::new("seyir-settings"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 56.).clamp(264., 358.));
                dialog_title(ui, Glyph::Settings, "Settings", None);
                ui.add_space(9.);
                ui.columns_const::<2, _>(|columns| {
                    for (column, (tab, icon, label)) in columns.iter_mut().zip([
                        (SettingsTab::Interface, Glyph::Interface, "Interface"),
                        (SettingsTab::Playback, Glyph::Play, "Playback"),
                    ]) {
                        if dialog_tab(column, icon, label, self.settings_tab == tab).clicked() {
                            self.settings_tab = tab;
                        }
                    }
                });
                ui.add_space(9.);
                // Reserve the footer before sizing the scroll area. On a font or
                // language change the modal may still have its previous height.
                let header = ui.next_widget_position().y - ui.min_rect().top();
                let footer_gap = 12.;
                let footer = footer_gap + ui.spacing().item_spacing.y + 40.;
                let body = (ctx.content_rect().height()
                    - frame.total_margin().sum().y
                    - header
                    - footer
                    - 16.)
                    .max(100.);
                let selected = egui::ScrollArea::vertical()
                    .id_salt(self.settings_tab)
                    .auto_shrink([false, true])
                    .max_height(body)
                    .min_scrolled_height(body)
                    .show(ui, |ui| {
                        if self.settings_tab == SettingsTab::Playback {
                            ui.strong(tr("Folder navigation"));
                            setting_switch(
                                ui,
                                Glyph::Image,
                                "Lock zoom while browsing",
                                &mut lock_zoom,
                            );
                            if lock_zoom {
                                setting_switch(
                                    ui,
                                    Glyph::Spotlight,
                                    "Keep zoom and position",
                                    &mut keep_position,
                                );
                            }
                            setting_switch(
                                ui,
                                Glyph::Refresh,
                                "Loop folder browsing",
                                &mut loop_browsing,
                            );
                            ui.horizontal(|ui| {
                                ui.label(tr("Transition"));
                                transition_picker(
                                    ui,
                                    "folder-default-transition",
                                    &mut browse_transition,
                                );
                            });
                            ui.add_space(8.);
                            ui.separator();
                            ui.strong(tr("Slideshow"));
                            ui.horizontal_wrapped(|ui| {
                                ui.label(tr("Interval"));
                                ui.add(
                                    egui::DragValue::new(&mut slideshow.seconds)
                                        .range(1..=60)
                                        .suffix(" s"),
                                );
                                ui.add_space(8.);
                                ui.label(tr("Transition"));
                                transition_picker(
                                    ui,
                                    "slideshow-default-transition",
                                    &mut slideshow.transition,
                                );
                            });
                            setting_switch(ui, Glyph::Refresh, "Loop", &mut slideshow.repeat);
                            setting_switch(ui, Glyph::Play, "Shuffle", &mut slideshow.shuffle);
                            slideshow::options(ui, &mut slideshow.presentation);
                            return None;
                        }
                        picking_language = language.picker(ui);
                        self.bindings.settings(ui);
                        ui.separator();
                        self.edit_folder_settings(ui);
                        ui.separator();
                        ui.strong(tr("Appearance"));
                        ui.horizontal(|ui| {
                            use egui::ThemePreference::{Dark, Light, System};
                            for (choice, label) in
                                [(System, "System"), (Light, "Light"), (Dark, "Dark")]
                            {
                                ui.selectable_value(&mut appearance, choice, tr(label));
                            }
                        });
                        ui.separator();
                        ui.strong(tr("Layout"));
                        ui.add_space(3.);
                        let selected = layout::choices(ui, self.layout);
                        ui.add_space(8.);
                        ui.separator();
                        let options = &mut self.extras.appearance;
                        let previous = (options.ambient, options.smooth, options.viewing);
                        setting_switch(
                            ui,
                            Glyph::Color,
                            "Image-tinted background",
                            &mut options.ambient,
                        );
                        setting_switch(ui, Glyph::Play, "Smooth motion", &mut options.smooth);
                        if options.viewing.settings(ui, self.browse.private) {
                            self.disk_cache.clear();
                        }
                        if previous != (options.ambient, options.smooth, options.viewing) {
                            self.disk_cache
                                .configure(options.viewing.cache_mb, self.browse.private);
                            if let Err(error) = options.save() {
                                self.report(Err(format!("Could not save settings: {error}")));
                            }
                        }
                        ui.strong(tr("Thumbnail size"));
                        ui.horizontal(|ui| {
                            for size in layout::ThumbnailSize::ALL {
                                ui.selectable_value(&mut thumbnail_size, size, tr(size.label()));
                            }
                        });
                        ui.separator();
                        ui.strong(tr("Panels"));
                        ui.add_space(3.);
                        setting_switch(ui, Glyph::Folder, "Folder browser", &mut browser);
                        if self.layout != Layout::Filmstrip {
                            setting_switch(ui, Glyph::Image, "Filmstrip", &mut strip);
                        }
                        setting_switch(ui, Glyph::Info, "Image properties", &mut image_info);
                        selected
                    })
                    .inner;
                ui.add_space(footer_gap);
                ui.horizontal(|ui| {
                    if dialog_button(ui, Glyph::Info, "About Seyir", false).clicked() {
                        self.about = Some(about::Page::Overview);
                        ui.close();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if dialog_button(ui, Glyph::Check, "Done", true).clicked() {
                            ui.close();
                        }
                    });
                });
                selected
            });
        if language != crate::i18n::current() {
            language.activate();
            picking_language = false;
            self.persist_settings();
            ctx.request_repaint();
        }
        if self.appearance != appearance {
            self.appearance = appearance;
            crate::theme::set_appearance(ctx, appearance);
            self.persist_settings();
        }
        self.set_browser_visible(browser);
        self.set_info_visible(image_info);
        if self.thumbnail_size != thumbnail_size {
            self.focus_folder_file = true;
            self.focus_strip = true;
        }
        if self.strip != strip
            || self.loop_browsing != loop_browsing
            || self.lock_zoom != lock_zoom
            || self.keep_position != keep_position
            || self.thumbnail_size != thumbnail_size
            || browse_transition != self.browse_transition
            || slideshow != self.slideshow_defaults
        {
            if self.strip != strip {
                self.focus_strip = true;
            }
            self.strip = strip;
            self.lock_zoom = lock_zoom;
            self.keep_position = keep_position;
            self.thumbnail_size = thumbnail_size;
            self.loop_browsing = loop_browsing;
            self.browse_transition = browse_transition;
            self.slideshow_defaults = slideshow;
            self.persist_settings();
        }
        if let Some(selected) = response.inner {
            self.next_layout = Some(selected);
            ctx.request_repaint();
        }
        if response.should_close() {
            self.settings_open = false;
        }
        crate::theme::install_ui_font(ctx, picking_language && self.settings_open);
    }

    fn app_menu(&mut self, ui: &mut egui::Ui, align: egui::RectAlign) {
        crate::chrome::more_menu(ui, align, |ui| self.more_tools_menu(ui));
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, floating: bool) {
        use crate::chrome;

        if floating {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.;
                chrome::brand(ui, &self.app_icon);
                self.toolbar_tools(ui);
                ui.separator();
                self.app_menu(ui, egui::RectAlign::TOP_END);
            });
        } else {
            chrome::row(ui, |ui| {
                chrome::brand(ui, &self.app_icon);
                self.toolbar_tools(ui);
                self.app_menu(ui, egui::RectAlign::BOTTOM_END);
            });
        }
    }

    fn tool_rail(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            crate::chrome::brand(ui, &self.app_icon);
            self.app_menu(ui, egui::RectAlign::RIGHT_START);
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("tool-rail-scroll")
            .show(ui, |ui| {
                ui.vertical_centered(|ui| self.toolbar_tools(ui));
            });
    }

    fn switching_images(&self) -> bool {
        self.loading
            && self.transition.is_some()
            && self
                .browse
                .loading_since
                .is_some_and(|t| t.elapsed() < LOADING_DELAY)
    }

    fn toolbar_tools(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{self, Icon, Tile};

        let has_picture = self.picture.is_some();
        let switching = self.switching_images();
        self.folder_toggle(ui);
        ui.separator();
        chrome::group(ui, |ui| {
            if Tile::new(Icon::Previous, "Previous image")
                .hint("Previous image · Left arrow")
                .enabled(self.can_navigate(false))
                .show(ui)
                .clicked()
            {
                self.navigate(false);
            }
            if Tile::new(Icon::Next, "Next image")
                .hint("Next image · Right arrow")
                .enabled(self.can_navigate(true))
                .show(ui)
                .clicked()
            {
                self.navigate(true);
            }
        });
        ui.separator();
        chrome::group(ui, |ui| {
            if Tile::new(Icon::ZoomOut, "Zoom out")
                .image_enabled(has_picture, switching)
                .show(ui)
                .clicked()
            {
                self.canvas.step_zoom(0.8);
            }
            if Tile::new(Icon::Fit, "Fit image")
                .hint("Fit image · 0")
                .image_enabled(has_picture, switching)
                .show(ui)
                .clicked()
            {
                self.canvas.fit();
            }
            if Tile::new(Icon::Actual, "Actual pixels")
                .hint("Actual pixels · 1")
                .image_enabled(has_picture, switching)
                .show(ui)
                .clicked()
            {
                self.canvas.set_zoom(1.);
            }
            if Tile::new(Icon::ZoomIn, "Zoom in")
                .image_enabled(has_picture, switching)
                .show(ui)
                .clicked()
            {
                self.canvas.step_zoom(1.25);
            }
            if Tile::new(Icon::Rotate, "Rotate right 90°")
                .image_enabled(self.can_transform_image(), switching)
                .show(ui)
                .clicked()
            {
                let before = self.canvas.angle;
                self.canvas.rotate_by(90.);
                self.finish_edit_controls(ui.ctx(), before, None);
            }
        });
        ui.separator();
        chrome::group(ui, |ui| {
            if Tile::new(Icon::Play, "Start Slideshow")
                .image_enabled(
                    self.slideshow.is_none() && self.has_slideshow_images(),
                    switching,
                )
                .show(ui)
                .clicked()
            {
                self.start_slideshow(ui.ctx());
            }
            if Tile::new(Icon::Info, "Info")
                .enabled(self.file.is_some())
                .selected(self.info.visible && self.file.is_some())
                .show(ui)
                .clicked()
            {
                self.toggle_info();
            }
            let full = ui.input(|input| input.viewport().fullscreen == Some(true));
            let hint = if full {
                "Exit full screen · F11"
            } else {
                "Full screen · F11"
            };
            if Tile::new(Icon::Fullscreen, "Full Screen")
                .hint(hint)
                .selected(full)
                .show(ui)
                .clicked()
            {
                self.toggle_fullscreen(ui.ctx());
            }
        });
    }

    fn folder_actions(&mut self, ui: &mut egui::Ui) -> Option<(PathBuf, Visit)> {
        let parent = if self.browse.scope.all_picks {
            self.file
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_owned)
                .or_else(|| self.folder.clone())
        } else {
            self.folder
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_owned)
        };
        let mut open_folder = None;
        let before = self.sort;
        let mut refresh = false;
        // Leave room for the other controls when embedded in the filmstrip.
        let inline = ui.layout().is_horizontal();
        let browse = !self.browse.scope.all_picks;
        if browse && !inline {
            open_folder = self
                .path_bar(ui, ui.available_width())
                .map(|p| (p, Visit::Open));
        }
        let narrow = browse && !inline && ui.available_width() < 188.;
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = 28.;
            ui.visuals_mut().widgets.inactive.corner_radius = egui::CornerRadius::same(8);
            let picks = !inline && self.browse.scope.all_picks && !self.entries.is_empty();
            if picks || browse {
                ui.spacing_mut().item_spacing.x = if narrow { 1. } else { 3. };
            }
            ui.horizontal(|ui| {
                if browse {
                    for (visit, icon, title) in [
                        (Visit::Back, Glyph::Previous, "Back"),
                        (Visit::Forward, Glyph::Next, "Forward"),
                    ] {
                        let target = self.history_target(visit);
                        if ui
                            .add_enabled_ui(target.is_some(), |ui| {
                                panel_ui::browser_action(ui, icon, title)
                            })
                            .inner
                            .clicked()
                        {
                            open_folder = target.map(|p| (p.to_owned(), visit));
                        }
                    }
                }
                if ui
                    .add_enabled_ui(parent.is_some(), |ui| {
                        panel_ui::browser_action(ui, Glyph::Up, "Parent folder")
                    })
                    .inner
                    .clicked()
                {
                    open_folder = parent.map(|p| (p, Visit::Open));
                }
                let controls = picks.then(|| picks_panel::Controls::new(ui, self));
                let buttons = controls
                    .as_ref()
                    .map_or(28. + ui.spacing().item_spacing.x, |c| c.width);
                let width = if narrow {
                    ui.available_width().max(38.)
                } else {
                    (ui.available_width() - buttons).max(61.)
                };
                // ComboBox width is a minimum. Bound its layout too so translated
                // sort labels always leave room for the controls on the right.
                let width = if inline { width.min(116.) } else { width };
                ui.allocate_ui(egui::vec2(width, 28.), |ui| {
                    egui::ComboBox::from_id_salt("folder-order")
                        .width(width)
                        .truncate()
                        .selected_text(match before {
                            work::Sort::Name => tr("Name"),
                            work::Sort::Modified => tr("Newest"),
                            work::Sort::Taken => tr("Date taken"),
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.sort, work::Sort::Name, tr("Name"));
                            ui.selectable_value(
                                &mut self.sort,
                                work::Sort::Modified,
                                tr("Newest first"),
                            );
                            ui.selectable_value(
                                &mut self.sort,
                                work::Sort::Taken,
                                tr("Date taken"),
                            )
                            .on_hover_text(tr(
                                "Newest capture first. Photos without an EXIF date appear last.",
                            ));
                            ui.separator();
                            if ui
                                .add(
                                    ActionButton::new(Glyph::Filter, "Filter")
                                        .active(self.browse.scope.filter != Default::default()),
                                )
                                .clicked()
                            {
                                self.start_filter();
                                ui.close();
                            }
                            if narrow
                                && ui
                                    .add(ActionButton::new(Glyph::Refresh, "Refresh folder"))
                                    .clicked()
                            {
                                refresh = true;
                                ui.close();
                            }
                            if !self.browse.scope.all_picks {
                                if ui
                                    .add(
                                        ActionButton::new(Glyph::Picks, "Show Picks Only")
                                            .toggle(self.browse.scope.filter.picks),
                                    )
                                    .clicked()
                                {
                                    self.toggle_picks_only();
                                    ui.close();
                                }
                                let tools = view_tools::Tool::Organize;
                                if tools.enabled(self)
                                    && let Some(root) = &self.folder
                                    && ui
                                        .add(ActionButton::new(Glyph::Folder, "Include subfolders"))
                                        .clicked()
                                {
                                    self.organizer = Some(organize::Organizer::include_subfolders(
                                        ui.ctx(),
                                        root.clone(),
                                    ));
                                    ui.close();
                                }
                                if ui
                                    .add_enabled(
                                        tools.enabled(self),
                                        ActionButton::new(Glyph::Folder, tools.label(self)),
                                    )
                                    .clicked()
                                {
                                    tools.run(self, ui.ctx());
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text(tr("Folder sort order"));
                });
                if let Some(controls) = controls {
                    refresh = controls.show(ui, self);
                } else if !narrow {
                    refresh =
                        panel_ui::browser_action(ui, Glyph::Refresh, "Refresh folder").clicked();
                }
            });
        });
        if refresh || before != self.sort {
            self.refresh_folder();
        }
        open_folder
    }

    fn browser(&mut self, ui: &mut egui::Ui) {
        self.browser_panel(ui, false);
    }

    fn folder_offline(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(reason) = &self.browse.unavailable else {
            return false;
        };
        ui.add_space(6.);
        let retry = ui
            .horizontal_wrapped(|ui| {
                ui.colored_label(ui.visuals().warn_fg_color, tr("Folder unavailable"))
                    .on_hover_text(reason);
                ui.add(ActionButton::new(Glyph::Refresh, "Retry")).clicked()
            })
            .inner;
        if retry {
            self.refresh_folder();
        }
        true
    }

    fn browser_panel(&mut self, ui: &mut egui::Ui, compact: bool) {
        let thumb_side = self.thumbnail_size.scale() * if compact { 30. } else { 36. };
        let row_height = thumb_side + if compact { 8. } else { 9. };
        if self.folder_header(ui, compact) {
            self.set_browser_visible(false);
            return;
        }
        if self.folder_navigation(ui) {
            return;
        }
        ui.add_space(if compact { 4. } else { 9. });
        if let Some((path, visit)) = self.folder_actions(ui) {
            self.visit_folder(path, visit);
            return;
        }
        #[cfg(mac_app_store)]
        if self.access_panel(ui) {
            return;
        }
        #[cfg(not(mac_app_store))]
        if self.folder.is_none() {
            crate::i18n::paragraph(ui, "Open a folder to browse its images.", true);
            return;
        }
        ui.add_space(if compact { 2. } else { 5. });
        ui.separator();
        ui.add_space(if compact { 1. } else { 3. });

        if self.folder_offline(ui) {
            return;
        }
        if self.browse.scope.all_picks {
            self.collection_header(ui);
        }
        if self.browse.scope.all_picks && self.entries.is_empty() {
            self.picks_empty(ui);
            return;
        }
        let mut missing = Vec::new();
        let focus = std::mem::take(&mut self.focus_folder_file)
            .then(|| self.current_index())
            .flatten();
        let mut scroll = gallery::vertical_list(
            ui,
            ("folder-list", self.browse.scope.all_picks),
            focus,
            row_height,
            ui.spacing().item_spacing.y,
            ui.available_height(),
        );
        if compact {
            scroll = scroll.auto_shrink([false, false]);
        }
        let peek = self.can_peek(ui.ctx());
        let mut context = None;
        let list = browser_rows::Rows {
            thumbnails: &self.thumbnails,
            marks: gallery::Marks {
                selection: None,
                picks: &self.browse.picks,
                rejected: &self.tools.review.rejects,
            },
            picks: self.browse.scope.all_picks,
            drag: false,
            thumb_side,
            height: row_height,
        };
        let clicked = scroll.show_rows(ui, row_height, self.entries.len(), |ui, rows| {
            let mut chosen = None;
            for index in rows {
                let entry = &self.entries[index];
                let marked = self.browse.panel_selection.indices.contains(&index);
                let selected = if !self.browse.panel_selection.indices.is_empty() {
                    marked
                } else {
                    self.file.as_ref() == Some(&entry.path)
                };
                let response = ui
                    .push_id(&entry.path, |ui| {
                        let (response, checked) =
                            list.row(ui, entry, selected, marked, &mut missing);
                        if checked && !peek {
                            chosen = Some((index, true));
                        }
                        let rect = response.rect;
                        if !entry.directory
                            && !peek
                            && (response.secondary_clicked() || response.context_menu_opened())
                        {
                            context = Some((index, response.clone()));
                        }
                        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if !entry.directory && response.hovered() {
                            if list.thumbnails.online_only(&entry.path) {
                                return response.on_hover_text(format!(
                                    "{}
{}",
                                    entry.path.display(),
                                    tr("Online only · Open to download")
                                ));
                            }
                            self.tools.hover_photo = Some((entry.path.clone(), rect));
                            if peek {
                                return response;
                            }
                            response.on_hover_text(format!(
                                "{}\n{}  ·  {}",
                                if self.browse.scope.all_picks {
                                    entry.path.display().to_string()
                                } else {
                                    entry.name.clone()
                                },
                                tr("Space"),
                                tr("Hold to preview")
                            ))
                        } else {
                            response.on_hover_text(entry.name.as_str())
                        }
                    })
                    .inner;
                if response.clicked() && !peek && chosen.is_none() {
                    chosen = Some((index, false));
                }
            }
            chosen
        });
        self.request_thumbnails(missing);
        if let Some((index, response)) = context {
            self.panel_thumbnail_menu(&response, index);
        } else if let Some((i, checkbox)) = clicked.inner {
            if !self.entries[i].directory && self.pick_row(i, checkbox, ui.input(|i| i.modifiers)) {
                return;
            }
            let entry = &self.entries[i];
            if entry.directory {
                self.open_folder(entry.path.clone());
            } else {
                self.browse_image(entry.path.clone());
            }
        }
    }

    fn request_thumbnails(&mut self, missing: Vec<PathBuf>) {
        for path in missing {
            if !self.thumbnails.needs(&path, self.thumbnails.edge as f32)
                || self.thumbnails.pending.iter().flatten().any(|p| p == &path)
            {
                continue;
            }
            let slots = &mut self.thumbnails.pending;
            let Some(slot) = slots.iter().position(Option::is_none) else {
                break;
            };
            slots[slot] = Some(path.clone());
            self.thumbs[slot].submit((
                path,
                self.thumbnails.edge,
                self.disk_cache.ticket(self.browse.private),
            ));
        }
    }

    fn folder_grid(&mut self, ui: &mut egui::Ui) {
        if let Some((path, visit)) = self.folder_actions(ui) {
            self.visit_folder(path, visit);
        } else if !self.folder_offline(ui) {
            self.thumbnail_contents(ui, true);
        }
    }

    fn thumbnail_browser(&mut self, ui: &mut egui::Ui, grid: bool) {
        if grid {
            self.folder_header(ui, false);
            if self.folder_navigation(ui) {
                return;
            }
            ui.add_space(9.);
            self.folder_grid(ui);
        } else {
            let actions = ui.horizontal(|ui| {
                if !self.browse.scope.all_picks {
                    let width = (ui.available_width() - 404.).max(90.);
                    if let Some(path) = self.path_bar(ui, width) {
                        return Some((path, Visit::Open));
                    }
                    self.favourite_star(ui);
                    self.favourites_menu(ui);
                }
                self.folder_actions(ui)
            });
            if let Some((path, visit)) = actions.inner {
                self.visit_folder(path, visit);
                return;
            }
            self.thumbnail_contents(ui, false);
        }
    }

    fn thumbnail_contents(&mut self, ui: &mut egui::Ui, grid: bool) {
        ui.add_space(5.);
        #[cfg(mac_app_store)]
        if self.access_panel(ui) {
            return;
        }
        if self.entries.is_empty() {
            if self.browse.scope.all_picks {
                self.picks_empty(ui);
            } else {
                crate::i18n::paragraph(ui, "There are no images or folders to show.", true);
            }
            return;
        }
        let focus =
            std::mem::take(&mut self.focus_folder_file).then(|| self.current_index().unwrap_or(0));
        let marks = gallery::Marks {
            selection: None,
            picks: &self.browse.picks,
            rejected: &self.tools.review.rejects,
        };
        let picks = grid && self.browse.scope.all_picks;
        let outcome = if picks {
            gallery::sheet(
                ui,
                gallery::Sheet {
                    jump: false,
                    rows: &[],
                    badges: None,
                    stacks: None,
                    entries: &self.entries,
                    indices: None,
                    quick: Some(&mut self.browse.panel_selection),
                },
                self.file.as_deref(),
                &self.thumbnails,
                marks,
                focus,
                self.thumbnail_size.scale(),
            )
        } else {
            let show = if grid {
                gallery::contact_sheet
            } else {
                gallery::filmstrip
            };
            show(
                ui,
                &self.entries,
                self.file.as_deref(),
                &self.thumbnails,
                gallery::Marks {
                    selection: Some((&self.browse.panel_selection, 0)),
                    ..marks
                },
                focus,
                self.thumbnail_size.scale(),
            )
        };
        self.request_thumbnails(outcome.missing);
        if let Some(hover) = outcome.hovered_image {
            self.tools.hover_photo = Some(hover);
        }
        if !self.can_peek(ui.ctx()) {
            if let Some((index, response)) = outcome.context {
                self.panel_thumbnail_menu(&response, index);
                return;
            }
            if let Some((path, _)) = outcome.toggle_pick {
                if self.browse.picks.contains(&path) {
                    self.selection_action(ui.ctx(), quick_grid::Action::Mark, vec![path]);
                }
                return;
            }
            if let Some(index) = outcome.clicked_index
                && !self.entries[index].directory
                && self.pick_row(index, false, ui.input(|i| i.modifiers))
            {
                return;
            }
        }
        if let Some((path, directory)) = outcome.selected
            && !self.can_peek(ui.ctx())
        {
            if directory {
                self.open_folder(path);
            } else {
                self.open_thumbnail(path, outcome.origin);
            }
        }
    }

    fn inspector(&mut self, ui: &mut egui::Ui, floating: bool) {
        let path = self.file.clone();
        let filename = path.as_deref().map(path_name);
        let file_hint = path.as_ref().map(|path| path.display().to_string());
        if floating {
            // Loading metadata briefly replaces a long form with one line.
            // Keep the user's window size while its contents change.
            ui.set_min_size(ui.available_size());
            if let Some((name, hint)) = filename.as_deref().zip(file_hint.as_deref()) {
                ui.add(egui::Label::new(RichText::new(name).weak()).truncate())
                    .on_hover_text(hint);
            }
        } else {
            panel_ui::title(
                ui,
                Glyph::Info,
                "Image info",
                filename.as_deref().zip(file_hint.as_deref()),
            );
        }
        if let Some(path) = &path {
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                if panel_ui::action(ui, Glyph::Reveal, reveal_label(), Some("Reveal"), false)
                    .clicked()
                    && let Err(error) = reveal(crate::archive::source(path))
                {
                    self.report(Err(error));
                }
                if panel_ui::action(ui, Glyph::Copy, "Copy path", Some("Copy path"), false)
                    .clicked()
                {
                    ui.ctx()
                        .copy_text(crate::archive::source(path).display().to_string());
                }
            });
        }
        ui.add_space(5.);
        ui.separator();
        ui.add_space(3.);
        let mut mode = None;
        egui::ScrollArea::vertical()
            .id_salt("image-info-body")
            .show(ui, |ui| {
                // Both local versions can be present, even if metadata is unavailable.
                self.local_info(ui);
                if let Some(error) = &self.info.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                let Some(info) = &self.info.loaded else {
                    if self.file.is_some() && self.info.error.is_none() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.weak(tr("Reading image info…"));
                        });
                    } else if let Some((image, _)) = &self.picture
                        && self.pasted()
                    {
                        ui.strong(tr(if self.edit_project.is_some() {
                            "Edit Project"
                        } else {
                            "Clipboard image"
                        }));
                        ui.weak(format!(
                            "{} × {} px",
                            image.pixels.width(),
                            image.pixels.height()
                        ));
                    } else if self.file.is_none() {
                        crate::i18n::paragraph(ui, "Open an image to see its details.", true);
                    }
                    return;
                };
                let dimensions = info.dimensions.or_else(|| {
                    self.picture
                        .as_ref()
                        .map(|(image, _)| [image.pixels.width(), image.pixels.height()])
                });
                let format = self
                    .picture
                    .as_ref()
                    .map_or(info.format.as_str(), |(image, _)| &image.format);
                image_details(ui, info, dimensions, format);
                photo_fields::show(ui, info, &mut self.info.show_missing);
                ui.add_space(7.);
                ui.separator();
                ui.add_space(5.);
                mode = privacy_panel::properties(ui, info, !self.info.saving && !self.saving_image);
            });
        if let Some(mode) = mode
            && let Some(path) = path
            && let Some(info) = &self.info.loaded
        {
            self.open_privacy(ui.ctx(), vec![path], Some(info.clone()), mode);
        }
    }

    fn write_metadata(&mut self, ctx: &egui::Context) {
        let (Some(path), Some(previous), Some(updated)) = (
            self.file.clone(),
            self.info.loaded.clone(),
            self.info.draft.clone(),
        ) else {
            return;
        };
        self.info.saving = true;
        self.info.error = None;
        let token = self.image_request;
        let post = post(self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            post(Reply::SavedInfo(
                token,
                metadata::write(&path, &previous, &updated),
            ));
        });
    }
}

impl eframe::App for Viewer {
    fn on_exit(&mut self) {
        self.flush_history(None);
        if self.magnifier_save_at.is_some() {
            self.persist_settings();
        }
        self.recovery.reset();
        self.save_review();
        self.remember_folder_view();
    }
    fn persist_egui_memory(&self) -> bool {
        false
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.touch_input.prepare(ctx, input);
        #[cfg(target_os = "macos")]
        // AppKit can suppress window theme events while a window has a forced appearance.
        if self.appearance == egui::ThemePreference::System
            && let Some(theme) = crate::theme::mac_system_theme()
        {
            input.system_theme = Some(theme);
        }
        #[cfg(target_os = "windows")]
        // Windows refreshes the title bar when its app color mode changes.
        if self.appearance != egui::ThemePreference::System
            && input.system_theme != ctx.system_theme()
        {
            crate::theme::set_appearance(ctx, self.appearance);
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.flush_history(Some(ctx));
        self.disk_cache
            .configure(self.extras.appearance.viewing.cache_mb, self.browse.private);
        crate::theme::input_style(ctx, self.extras.appearance.smooth);
        let previous_image_request = self.image_request;
        let previous_lens = self.tools.magnifier.options;
        if let Some(layout) = self.next_layout.take() {
            self.change_layout(ctx, layout);
        }
        self.poll_picker(ctx);
        self.receive(ctx);
        #[cfg(not(mac_app_store))]
        {
            let idle = !self.image_dialog_open()
                && !self.has_preview_editor()
                && !self.settings_open
                && self.slideshow.is_none()
                && !self.editing_image
                && !self.saving_image
                && !self.loading;
            self.updates.check.tick(ctx, frame, idle);
        }
        self.watch_tick(ctx);
        self.external_tick(ctx);
        // Queue Finder opens and drops while a modal or write owns the current image.
        let ready = !self.image_dialog_open()
            && self.tools.grid.is_none()
            && !self.saving_image
            && !self.info.saving
            && !self.editing_image;
        let mut next = Vec::new();
        if ctx.current_pass_index() == 0
            && ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::WindowFocused(true)))
            })
        {
            self.browse.refresh_picks();
        }
        if let Ok(mut files) = self.incoming.lock() {
            ctx.input(|i| {
                if self.collage.is_some() || self.region_editor_open() {
                    return;
                }
                files.extend(
                    i.raw
                        .dropped_files
                        .iter()
                        .filter_map(|item| item.path.clone()),
                )
            });
            if ready {
                next.extend(files.drain(..));
            }
        }
        if !next.is_empty() {
            self.open_input(ctx, next);
        }
        if self.can_paste_into_area()
            && self.picker.is_none()
            && ctx.current_pass_index() == 0
            && let Some(path) = ctx.input(|i| i.raw.dropped_files.first()?.path.clone())
        {
            self.insert_file(ctx, path);
        }
        self.check_close(ctx);
        #[cfg(windows)]
        if native_menu::take_paste()
            && (Self::area_clipboard_shortcut_allowed(ctx)
                || (self.photo_menu_open(ctx) && !native_menu::text_focused(ctx)))
        {
            egui::Popup::close_all(ctx);
            self.paste_image(ctx);
        } else {
            self.shortcuts(ctx);
        }
        #[cfg(not(windows))]
        self.shortcuts(ctx);
        self.tick_slideshow(ctx);
        self.tick_animation(ctx);
        // Ease only the controls. Image opacity and geometry stay fixed.
        if crate::theme::smooth(ctx) {
            ctx.animate_bool_with_time(
                "area-controls-visible".into(),
                self.region_editor_open() || self.applying_areas(),
                0.13,
            );
        }

        self.tools.hover_photo = None;
        if self.region_editor_open() || self.applying_areas() {
            self.show_crop(ctx);
        } else {
            self.workspace(ctx);
            self.folder_peek(ctx);
            self.quick_jump(ctx);
            self.jump_number(ctx);
        }
        if !ctx.input(|input| input.pointer.primary_down()) {
            self.edit_history.finish_rotation(self.canvas.angle);
        }
        if self.external.confirming() {
            self.external_prompt(ctx);
        } else if self.pending_leave.is_some() {
            self.unsaved_prompt(ctx);
        } else if let Some(page) = self.about {
            self.show_about(ctx, page);
        } else if self.shortcuts_open {
            self.show_shortcuts(ctx);
        } else if self.settings_open {
            self.settings(ctx);
        } else if self.export.is_some() {
            self.export_options(ctx);
        } else if self.save_confirmation.is_some() {
            self.save_original_prompt(ctx);
        } else if self.perspective.is_some() {
            self.show_perspective(ctx);
        } else if self.paste_open() {
            self.show_paste_edits(ctx);
        } else if self.history_open() {
            self.show_history(ctx);
        } else if self.crop.is_some() && !self.region_editor_open() {
            self.show_crop(ctx);
        }
        self.show_inspection(ctx);
        self.compare_board(ctx);
        self.show_tool_dialog(ctx);
        self.commands(ctx);
        self.visual_recents(ctx);
        self.show_organizer(ctx);
        self.show_collections(ctx);
        self.show_batch(ctx);
        self.show_privacy(ctx);
        if let Some(editor) = &mut self.collage {
            editor.track_file_drag(ctx, frame);
        }
        self.show_collage(ctx);
        self.show_filter(ctx);
        self.show_folder_find(ctx);
        self.show_file_controls(ctx);
        self.show_delete_saved_edit(ctx);
        self.checkpoint(ctx, Instant::now());
        self.recovery_prompt(ctx);
        self.edit_notice(ctx);
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.remember_folder_view();
        }
        self.sync_native_menu(ctx);
        // A trackpad can deliver many zoom updates per second. Persist only
        // after the gesture settles, even if the controls have since closed.
        let now = ctx.input(|i| i.time);
        if self.tools.magnifier.options != previous_lens {
            self.magnifier_save_at = Some(now + 0.45);
        }
        if let Some(deadline) = self.magnifier_save_at {
            if now >= deadline {
                self.magnifier_save_at = None;
                self.persist_settings();
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(deadline - now));
            }
        }
        if self.image_request != previous_image_request {
            let title = self.file.as_deref().map_or_else(
                || {
                    if let Some(doc) = &self.edit_project {
                        format!("{} — Seyir", path_name(&doc.path))
                    } else if self.pasted() {
                        format!("{} — Seyir", tr("Clipboard image"))
                    } else {
                        concat!("Seyir ", env!("CARGO_PKG_VERSION")).to_owned()
                    }
                },
                |path| format!("{} — Seyir", path_name(path)),
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }
}

impl Viewer {
    fn workspace(&mut self, ctx: &egui::Context) {
        // Expire successful actions before either the status bar or the floating
        // overlay paints. Schedule a frame even if the mouse stays still.
        if let Some(deadline) = self.status_until {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.clear_status();
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        if !egui::Popup::is_any_open(ctx) {
            self.tools.thumbnail_target = None;
        }
        let scale = self
            .tools
            .grid
            .as_ref()
            .map_or(self.thumbnail_size.scale(), |g| g.scale);
        // Allow room for a full visible sheet and a scrolling margin, while
        // capping physical texture size on dense displays.
        let (capacity, edge) =
            thumbnail_budget(ctx.content_rect().size(), scale, ctx.pixels_per_point());
        self.thumbnails.edge = edge;
        self.thumbnails.capacity = capacity;
        self.thumbnails.trim();
        use crate::theme;

        if self.tools.grid.is_some() {
            self.grid_frame(ctx);
            return;
        }
        if self.tools.review.active {
            egui::TopBottomPanel::bottom("smart-review")
                .frame(theme::bar(ctx, 10))
                .show(ctx, |ui| self.review_bar(ui));
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::canvas(ctx)))
                .show(ctx, |ui| self.image_stage(ui, false));
            return;
        }
        let layout = self.layout;
        let playing = self.slideshow.is_some();
        let fullscreen = ctx.input(|input| input.viewport().fullscreen == Some(true));
        if self.tools.borderless.is_some() && !fullscreen && !playing {
            self.viewer_adjustments(ctx);
            let stage = egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::canvas(ctx)))
                .show(ctx, |ui| self.image_stage(ui, true))
                .response
                .rect;
            self.floating_panels(ctx, stage, Layout::FocusMode);
            self.edge_controls(ctx);
            return;
        }
        if playing || fullscreen {
            if playing {
                self.update_slideshow_controls(ctx);
            } else {
                self.viewer_adjustments(ctx);
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::canvas(ctx)))
                .show(ctx, |ui| self.image_stage(ui, !playing));
            if playing {
                self.show_slideshow_controls(ctx);
            }
            return;
        }
        let window_width = ctx.content_rect().width();
        let floating = layout == Layout::FloatingControls;
        if !matches!(
            layout,
            Layout::ToolRail | Layout::FocusMode | Layout::FloatingControls
        ) {
            egui::TopBottomPanel::top("toolbar")
                .frame(theme::bar(
                    ctx,
                    if layout == Layout::StudioDesk { 9 } else { 7 },
                ))
                .show(ctx, |ui| self.toolbar(ui, false));
        }
        if !floating {
            egui::TopBottomPanel::bottom("status")
                .frame(theme::bar(ctx, 5))
                .show(ctx, |ui| self.status_bar(ui));
        }

        if self.strip
            && layout != Layout::Filmstrip
            && self.file.is_some()
            && self.entries.last().is_some_and(|entry| !entry.directory)
        {
            egui::TopBottomPanel::bottom("quick-strip")
                .exact_height(gallery::FILMSTRIP_HEIGHT * self.thumbnail_size.scale() + 12.)
                .frame(theme::bar(ctx, 6))
                .show(ctx, |ui| self.quick_strip(ui));
        }
        if layout == Layout::ToolRail {
            egui::SidePanel::left("tool-rail")
                .exact_width(64.)
                .frame(theme::bar(ctx, 6).inner_margin(egui::Margin::symmetric(4, 6)))
                .show(ctx, |ui| self.tool_rail(ui));
        }
        let folder = self.browser && self.folder.is_some();
        let info = self.info.visible && self.file.is_some();
        if folder {
            match layout {
                Layout::StudioDesk => {
                    egui::SidePanel::left("studio-folder")
                        .default_width(216.)
                        .width_range(166. ..=(window_width * 0.60).clamp(166., 760.))
                        .frame(theme::bar(ctx, 12))
                        .show(ctx, |ui| self.browser(ui));
                }
                Layout::Filmstrip => {
                    egui::TopBottomPanel::bottom("filmstrip")
                        .exact_height(gallery::FILMSTRIP_HEIGHT * self.thumbnail_size.scale() + 48.)
                        .frame(theme::bar(ctx, 6))
                        .show(ctx, |ui| self.thumbnail_browser(ui, false));
                }
                Layout::ContactSheet => {
                    egui::SidePanel::left("contact-sheet")
                        .default_width((window_width * 0.36).clamp(230., 470.))
                        .width_range(230. ..=(window_width * 0.60).clamp(230., 760.))
                        .frame(theme::bar(ctx, 12))
                        .show(ctx, |ui| self.thumbnail_browser(ui, true));
                }
                Layout::ToolRail => {
                    egui::SidePanel::right("rail-folder")
                        .default_width(234.)
                        .width_range(170. ..=(window_width * 0.60).clamp(170., 760.))
                        .frame(theme::bar(ctx, 12))
                        .show(ctx, |ui| self.browser(ui));
                }
                Layout::FocusMode | Layout::FloatingControls => {}
            }
        }
        if info && layout == Layout::StudioDesk {
            egui::SidePanel::right("studio-image-info")
                .default_width(250.)
                .width_range(200. ..=(window_width * 0.34).clamp(200., 390.))
                .frame(theme::bar(ctx, 12))
                .show(ctx, |ui| self.inspector(ui, false));
        }

        self.viewer_adjustments(ctx);
        let mut canvas_frame = egui::Frame::new().fill(self.stage_color(ctx));
        if layout == Layout::FocusMode {
            canvas_frame = canvas_frame.inner_margin(egui::Margin {
                bottom: if ctx.content_rect().width() < 654. {
                    108
                } else {
                    70
                },
                ..egui::Margin::ZERO
            });
        }
        let stage = egui::CentralPanel::default()
            .frame(canvas_frame)
            .show(ctx, |ui| self.image_stage(ui, false))
            .response
            .rect;
        self.floating_panels(ctx, stage, layout);
    }

    fn floating_panels(&mut self, ctx: &egui::Context, stage: egui::Rect, layout: Layout) {
        use crate::theme;
        let folder = self.browser && self.folder.is_some();
        let info = self.info.visible && self.file.is_some();
        let smooth = self.extras.appearance.smooth;
        let folder_fade = ctx.animate_bool_with_time(
            "browser-visibility".into(),
            folder && layout.uses_floating_browser(),
            if smooth { 0.14 } else { 0. },
        );
        if (folder || (smooth && folder_fade > 0. && self.folder.is_some()))
            && layout.uses_floating_browser()
        {
            self.floating_folder(ctx, stage);
        }
        if layout == Layout::FocusMode && self.tools.borderless.is_none() {
            self.focus_tools(ctx, stage);
        } else if layout == Layout::FloatingControls {
            self.floating_controls(ctx, stage);
        }
        let info_fade = ctx.animate_bool_with_time(
            "properties-visibility".into(),
            info,
            if smooth { 0.14 } else { 0. },
        );
        if (info || (smooth && info_fade > 0. && self.file.is_some()))
            && layout != Layout::StudioDesk
        {
            let mut open = info;
            let placement = panel_memory::Panel::new(
                ctx,
                "floating-info.json",
                stage,
                stage.right_top() + egui::vec2(-270., 10.),
                egui::vec2(266., 320.),
            );
            let panel = egui::Window::new(tr("Image Properties"))
                .id(egui::Id::new("floating-image-info"))
                .enabled(info)
                .fade_in(smooth)
                .fade_out(smooth)
                .open(&mut open)
                .default_pos(placement.rect.min)
                .constrain_to(stage)
                .default_width((placement.rect.width() - 20.).max(204.))
                .min_width(204.)
                .max_height((stage.height() - 30.).max(140.))
                .frame(theme::floating(ctx))
                .show(ctx, |ui| self.inspector(ui, true));
            if let Some(panel) = panel {
                placement.remember(ctx, panel.response.rect);
            }
            if info && !open {
                self.set_info_visible(false);
            }
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, Tile};

        let settings_hint = if cfg!(target_os = "macos") {
            "Settings · ⌘,"
        } else {
            "Settings · Ctrl+,"
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if Tile::new(Icon::Settings, "Settings…")
                .hint(settings_hint)
                .show(ui)
                .clicked()
            {
                self.settings_open = true;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(path) = &self.file {
                        let target = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(self.image_label(&path_name(path))).strong(),
                                )
                                .truncate()
                                .sense(egui::Sense::click_and_drag()),
                            )
                            .on_hover_text(format!(
                                "{}  ·  {}",
                                path_name(path),
                                tr("Drag original file")
                            ));
                        self.jump_target(ui, target.rect);
                        if target.drag_started() && !self.in_archive() {
                            self.drag_original();
                        }
                    }
                    if let Some((image, _)) = &self.picture {
                        ui.weak(format!(
                            "{} × {} px · {} · {:.0}% · {:.1}°",
                            image.pixels.width(),
                            image.pixels.height(),
                            image.format,
                            self.canvas.zoom_ratio() * 100.,
                            self.canvas.angle
                        ));
                    }
                    if !self.status.is_empty() {
                        let text = RichText::new(tr(&self.status));
                        ui.label(if self.error {
                            text.color(ui.visuals().error_fg_color)
                        } else {
                            text.weak()
                        });
                    }
                });
            });
        });
    }

    fn floating_folder(&mut self, ctx: &egui::Context, stage: egui::Rect) {
        use crate::theme;

        let bounds = stage.shrink(10.);
        let max_size = (bounds.size() - egui::vec2(20., 80.)).max(Vec2::splat(1.));
        let padding = Vec2::splat(22.);
        let placement = panel_memory::Panel::new(
            ctx,
            "floating-folder.json",
            bounds,
            bounds.left_top(),
            egui::vec2(286., stage.height() * 0.72) + padding,
        );
        let mut visible = self.browser;
        let panel = egui::Window::new(tr("Folder browser"))
            .enabled(visible)
            .open(&mut visible)
            .fade_out(self.extras.appearance.smooth)
            .id(egui::Id::new("focus-folder"))
            .fade_in(self.extras.appearance.smooth)
            .default_pos(placement.rect.min)
            .movable(true)
            .constrain_to(bounds)
            .title_bar(false)
            .resizable(true)
            .min_size(
                egui::vec2(
                    218.,
                    if !self.favourites.folders().is_empty() {
                        282.
                    } else {
                        207.
                    },
                )
                .min(max_size),
            )
            .max_size(max_size)
            .default_size(
                (placement.rect.size() - padding)
                    .min(max_size)
                    .max(Vec2::ZERO),
            )
            .frame(theme::floating(ctx).inner_margin(10))
            .show(ctx, |ui| self.browser_panel(ui, true));
        if let Some(panel) = panel {
            placement.remember(ctx, panel.response.rect);
        }
    }

    fn folder_header(&mut self, ui: &mut egui::Ui, floating: bool) -> bool {
        self.favourites.resize(ui.available_width());
        let name = if self.browse.scope.all_picks {
            tr("Picks").to_owned()
        } else {
            self.folder
                .as_deref()
                .map_or_else(|| tr("Folder").into(), path_name)
        };
        ui.horizontal(|ui| {
            let grip = floating.then(|| panel_ui::drag_grip(ui));
            let (icon, _) = ui.allocate_exact_size(egui::vec2(32., 36.), egui::Sense::hover());
            if self.browse.scope.all_picks {
                panel_ui::glyph(
                    ui,
                    icon.shrink(3.),
                    Glyph::Picks,
                    ui.visuals().selection.stroke.color,
                );
            } else {
                panel_ui::folder_art(ui, icon);
            }
            let can_star = !self.browse.scope.all_picks && self.folder.is_some();
            let buttons = f32::from(u8::from(floating) + u8::from(can_star));
            let name_width =
                (ui.available_width() - buttons * (28. + ui.spacing().item_spacing.x)).max(1.);
            let (mut label, title) =
                ui.allocate_exact_size(egui::vec2(name_width, 36.), egui::Sense::hover());
            if let Some(grip) = grip {
                panel_ui::drag_cursor(ui, grip.union(label));
            }
            if let Some(folder) = &self.folder {
                title.on_hover_text(if self.browse.scope.all_picks {
                    name.clone()
                } else {
                    work::display_name(folder.as_os_str())
                });
                // All sort modes group folders before files.
                let folders = self.entries.partition_point(|entry| entry.directory);
                let images = self.entries.len() - folders;
                let marked = self.browse.panel_selection.indices.len();
                let mut summary = if marked > 0 {
                    format!("{} · {marked} / {images}", tr("Selection"))
                } else {
                    crate::i18n::count_label(images, false)
                };
                if folders > 0 && name_width >= 125. {
                    summary.push_str("  ·  ");
                    summary.push_str(&crate::i18n::count_label(folders, true));
                }
                if self.favourites.split_active() && !self.browse.scope.all_picks {
                    summary.push_str("  ·  ");
                    summary.push_str(tr("Split View"));
                }
                let mut detail = label;
                label.max.y = label.top() + 20.;
                detail.min.y = label.bottom();
                panel_ui::clipped_text(ui, detail, &summary, 11., ui.visuals().weak_text_color());
            }
            panel_ui::clipped_text(ui, label, &name, 14., ui.visuals().text_color());
            if can_star {
                self.favourite_star(ui);
            }
            floating && panel_ui::browser_action(ui, Glyph::Close, "Hide folder browser").clicked()
        })
        .inner
    }

    fn focus_tools(&mut self, ctx: &egui::Context, stage: egui::Rect) {
        use crate::theme;

        egui::Area::new(egui::Id::new("focus-tools"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(stage.center_bottom() - egui::vec2(0., 12.))
            .constrain_to(stage)
            .show(ctx, |ui| {
                theme::menu_frame(&ctx.style())
                    .inner_margin(8)
                    .show(ui, |ui| {
                        self.toolbar(ui, true);
                    });
            });
    }

    fn folder_toggle(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, Tile};

        let label = if self.browser {
            "Hide Folder Browser"
        } else {
            "Show Folder Browser"
        };
        if Tile::new(Icon::FolderPane, label)
            .enabled(self.folder.is_some())
            .selected(self.browser && self.folder.is_some())
            .show(ui)
            .clicked()
        {
            self.set_browser_visible(!self.browser);
        }
    }

    fn floating_controls(&mut self, ctx: &egui::Context, stage: egui::Rect) {
        use crate::chrome::{Icon, Tile};
        use crate::theme;
        let has_picture = self.picture.is_some();
        let switching = self.switching_images();
        egui::Area::new(egui::Id::new("floating-controls"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(stage.center_bottom() - egui::vec2(0., 16.))
            .constrain_to(stage)
            .show(ctx, |ui| {
                theme::menu_frame(&ctx.style())
                    .inner_margin(egui::Margin::symmetric(7, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.;
                            if !has_picture
                                && self.transition.is_none()
                                && Tile::new(Icon::OpenImage, "Open Image…").show(ui).clicked()
                            {
                                self.pick(PickKind::Image);
                            }
                            if Tile::new(Icon::ZoomOut, "Zoom Out")
                                .image_enabled(has_picture, switching)
                                .show(ui)
                                .clicked()
                            {
                                self.canvas.step_zoom(0.8);
                            }
                            if Tile::new(Icon::ZoomIn, "Zoom In")
                                .image_enabled(has_picture, switching)
                                .show(ui)
                                .clicked()
                            {
                                self.canvas.step_zoom(1.25);
                            }
                            ui.separator();
                            if Tile::new(Icon::Previous, "Previous Image")
                                .hint("Previous Image · Left arrow")
                                .enabled(self.can_navigate(false))
                                .show(ui)
                                .clicked()
                            {
                                self.navigate(false);
                            }
                            if Tile::new(Icon::Next, "Next Image")
                                .hint("Next Image · Right arrow")
                                .enabled(self.can_navigate(true))
                                .show(ui)
                                .clicked()
                            {
                                self.navigate(true);
                            }
                            ui.separator();
                            self.folder_toggle(ui);
                            if Tile::new(Icon::Play, "Start Slideshow")
                                .image_enabled(self.has_slideshow_images(), switching)
                                .show(ui)
                                .clicked()
                            {
                                self.start_slideshow(ctx);
                            }
                            let fullscreen =
                                ui.input(|input| input.viewport().fullscreen == Some(true));
                            let label = if fullscreen {
                                "Exit Full Screen · F11"
                            } else {
                                "Full Screen · F11"
                            };
                            if Tile::new(Icon::Fullscreen, label)
                                .selected(fullscreen)
                                .show(ui)
                                .clicked()
                            {
                                self.toggle_fullscreen(ctx);
                            }
                            ui.separator();
                            self.app_menu(ui, egui::RectAlign::TOP_END);
                        });
                    });
            });

        let stage_shows_error = self.error && self.picture.is_none() && self.file.is_some();
        if !self.loading && !self.status.is_empty() && !stage_shows_error {
            egui::Area::new(egui::Id::new("floating-action-status"))
                .order(egui::Order::Foreground)
                .interactable(false)
                .pivot(egui::Align2::CENTER_TOP)
                .fixed_pos(stage.center_top() + egui::vec2(0., 12.))
                .constrain_to(stage)
                .show(ctx, |ui| {
                    theme::notice(ctx).show(ui, |ui| {
                        ui.set_max_width((stage.width() - 36.).clamp(170., 440.));
                        let ink = if self.error {
                            ui.visuals().error_fg_color
                        } else {
                            ui.visuals().text_color()
                        };
                        ui.label(RichText::new(tr(&self.status)).size(12.).color(ink));
                    });
                });
        }
    }

    fn more_tools_menu(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, menu_item, submenu};

        ui.set_width(192.);
        submenu(ui, Icon::File, "File", |ui| self.file_actions(ui));
        self.view_menu(ui, MenuScope::Main);
        #[cfg(windows)]
        if let Some(menu) = &self.menu_bar {
            let label = if menu.visible() {
                "Hide Menu Bar"
            } else {
                "Show Menu Bar"
            };
            if menu_item(
                ui,
                Icon::Menu,
                label,
                true,
                if menu.visible() { "" } else { "Alt" },
            ) {
                menu.set_visible(!menu.visible());
            }
        }
        ui.separator();
        self.edit_image_menu(ui, MenuScope::Main);
        self.collage_menu(ui);
        self.manage_images_menu(ui);
        ui.separator();
        self.history_actions(ui, MenuScope::Main);
        ui.separator();
        self.picks_menu(ui);
        let strip = if self.strip_visible() {
            "Hide Filmstrip"
        } else {
            "Show Filmstrip"
        };
        if menu_item(ui, Icon::FolderPane, strip, true, self.bindings.label("T")) {
            self.toggle_strip();
        }
        self.properties_action(ui);
        ui.separator();
        let shortcut = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::Comma,
        ));
        let search_key = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::K,
        ));
        if menu_item(ui, Icon::Menu, "Find a command…", true, &search_key) {
            self.tools.search = Some(Default::default());
        }
        if menu_item(ui, Icon::Settings, "Settings…", true, &shortcut) {
            self.settings_open = true;
        }
        submenu(ui, Icon::Info, "Help", |ui| self.help_menu(ui));
        #[cfg(not(mac_app_store))]
        if self.updates.check.badge() && self.release_badge(ui) {
            ui.close();
        }
    }

    #[cfg(not(mac_app_store))]
    fn release_badge(&mut self, ui: &mut egui::Ui) -> bool {
        ui.horizontal(|ui| {
            if ui
                .add(panel_ui::ActionButton::new(Glyph::Close, "Dismiss").compact(true))
                .clicked()
            {
                self.updates.check.dismiss();
            }
            if ui.link(tr("Update available")).clicked() {
                self.about = Some(about::Page::Updates);
                return true;
            }
            false
        })
        .inner
    }

    fn properties_action(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, menu_item};
        let properties = if self.info.visible {
            "Hide Image Properties"
        } else {
            "Show Image Properties"
        };
        if menu_item(ui, Icon::Info, properties, self.file.is_some(), "") {
            self.toggle_info();
        }
    }

    fn history_actions(&mut self, ui: &mut egui::Ui, scope: MenuScope) {
        if let Some(action) = self.image_edit_tools().history_menu(ui, scope) {
            self.apply_image_edit(ui.ctx(), action);
        }
    }

    fn edit_image_menu(&mut self, ui: &mut egui::Ui, scope: MenuScope) {
        use crate::chrome;
        chrome::edit_menu(ui, self.picture.is_some(), |ui, focus| {
            let tools = self.image_edit_tools();
            let before = self.canvas.angle;
            let action = chrome::edit_panel(ui, &mut self.canvas, tools, focus, scope);
            self.finish_edit_controls(ui.ctx(), before, action);
            self.saved_edit_menu(ui);
        });
    }

    fn manage_images_menu(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{self, Icon};
        let manage = self.picture.is_some() || self.can_manage_file(files::FileAction::Restore);
        chrome::submenu_enabled(ui, Icon::ManageImages, "Manage Images", manage, |ui| {
            ui.set_min_width(202.);
            self.copy_actions(ui);
            ui.separator();
            for tool in view_tools::Tool::FILE {
                tool.item(self, ui);
            }
            ui.separator();
            self.file_management_actions(ui);
        });
    }

    fn image_caption(&self, ui: &egui::Ui, view: egui::Rect, has_status_bar: bool) {
        if let Some((text, at)) = self.browse.note
            && at.elapsed() < Duration::from_millis(1100)
            && (text != "Focus check" || self.tools.focus.is_some())
        {
            let painter = ui.painter().with_clip_rect(view);
            let caption = if text == "Focus check" {
                format!("{}  ·  {}", tr(text), self.bindings.label("H"))
            } else {
                tr(text).to_owned()
            };
            let galley = painter.layout_no_wrap(
                caption,
                egui::FontId::proportional(13.),
                ui.visuals().text_color(),
            );
            let feedback = matches!(text, "Copied" | "Saved");
            let marked = feedback || matches!(text, "Picked" | "Rejected");
            let age = at.elapsed().as_secs_f32();
            let slide = if self.extras.appearance.smooth {
                (1. - age * 7.).max(0.).powi(2) * 7.
            } else {
                0.
            };
            let rect = egui::Rect::from_center_size(
                view.center_top() + egui::vec2(0., 29. - slide),
                galley.size() + egui::vec2(if marked { 46. } else { 26. }, 12.),
            );
            painter.rect_filled(
                rect.translate(egui::vec2(0., 2.)).expand(1.),
                15,
                Color32::from_black_alpha(28),
            );
            painter.rect_filled(rect, 14, ui.visuals().window_fill);
            painter.rect_stroke(
                rect,
                14,
                ui.visuals().window_stroke,
                egui::StrokeKind::Inside,
            );
            painter.galley(
                rect.min + egui::vec2(if marked { 33. } else { 13. }, 6.),
                galley,
                ui.visuals().text_color(),
            );
            if feedback {
                panel_ui::glyph(
                    ui,
                    egui::Rect::from_center_size(
                        rect.left_center() + egui::vec2(17., 0.),
                        Vec2::splat(17.),
                    ),
                    if text == "Saved" {
                        panel_ui::Glyph::Save
                    } else {
                        panel_ui::Glyph::Copy
                    },
                    ui.visuals().selection.stroke.color,
                );
                if slide > 0. {
                    ui.ctx().request_repaint();
                }
            } else if marked {
                let t = (at.elapsed().as_secs_f32() / 0.15).min(1.);
                let side = 19. * (1. - (1. - t).powi(3));
                gallery::badge(
                    ui,
                    egui::Rect::from_center_size(
                        rect.left_center() + egui::vec2(14., 3.),
                        Vec2::splat(21.),
                    ),
                    text == "Rejected",
                    side / 19.,
                );
                if t < 1. {
                    ui.ctx().request_repaint()
                }
            }
            ui.ctx()
                .request_repaint_after(Duration::from_millis(1100).saturating_sub(at.elapsed()));
        }
        let Some(path) = &self.file else { return };
        let age = self.caption_since.elapsed().as_secs_f32();
        let boundary = self.boundary_hint.filter(|_| age < 2.2);
        if has_status_bar && boundary.is_none() && !self.extras.appearance.viewing.details {
            return;
        }
        let bottom = view.left_bottom() + egui::vec2(12., -12.);
        let hot_corner = egui::Rect::from_min_max(
            bottom - egui::vec2(10., 44.),
            bottom + egui::vec2(180., 10.),
        );
        let hovered = ui.rect_contains_pointer(hot_corner);
        if !hovered && age >= 2.2 {
            return;
        }
        let alpha = if hovered {
            1.
        } else {
            ((2.2 - age) / 0.2).clamp(0., 1.)
        };
        if hovered && boundary.is_some() {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f32(2.2 - age));
        } else if !hovered {
            if age < 2. {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f32(2. - age));
            } else {
                ui.ctx().request_repaint();
            }
        }
        let mut label = self.image_label(boundary.unwrap_or(&path_name(path)));
        if boundary.is_none()
            && self.extras.appearance.viewing.details
            && let Some((photo, _)) = &self.picture
        {
            let (w, h) = canvas::oriented_size(photo.pixels.dimensions(), self.canvas.angle);
            label.push_str(&format!("  ·  {w} × {h} px"));
            if let Some(n) = self.extras.file_bytes {
                label.push_str(&format!("  ·  {}", bytes_label(n)));
            }
        }
        let color = Color32::WHITE.gamma_multiply(alpha);
        let mut job =
            egui::text::LayoutJob::simple_singleline(label, egui::FontId::proportional(13.), color);
        job.wrap.max_rows = 1;
        job.wrap.max_width = (view.width() - 48.).max(1.);
        let galley = ui.painter().layout_job(job);
        let rect = egui::Rect::from_min_size(
            bottom - egui::vec2(0., galley.size().y + 10.),
            galley.size() + egui::vec2(16., 10.),
        );
        ui.painter()
            .rect_filled(rect, 5., Color32::from_black_alpha((195. * alpha) as u8));
        ui.painter()
            .galley(rect.min + egui::vec2(8., 5.), galley, color);
        self.jump_target(ui, rect);
    }

    fn toggle_comparison(&mut self) {
        self.tools.split = None;
        self.end_review();
        if self.reference.take().is_some() || self.slideshow.is_some() {
            return;
        }
        if self.picture.is_none() || self.file.is_none() {
            return;
        }
        self.pin_for_compare();
        if let Some(path) = self.neighbor(true).or_else(|| self.neighbor(false)) {
            self.browse_image(path);
        }
    }

    fn pin_for_compare(&mut self) {
        let (Some((image, texture)), Some(file)) = (&self.picture, &self.file) else {
            return;
        };
        self.browse.swapped = false;
        self.reference = Some(Reference {
            detail: (texture.size()[0] < image.pixels.width() as usize).then(|| image.clone()),
            name: path_name(file),
            texture: texture.clone(),
            size: [image.pixels.width(), image.pixels.height()],
            canvas: self.canvas.clone(),
        });
    }

    fn keep_winner(&mut self) {
        if self.reference.is_none() || self.picture.is_none() {
            return;
        }
        let Some(path) = self.neighbor(true).or_else(|| self.neighbor(false)) else {
            return;
        };
        if !self.guard_edits(Destination::Winner(path.clone())) {
            self.pin_winner(path);
        }
    }

    fn pin_winner(&mut self, path: PathBuf) {
        if let (Some(reference), Some((image, texture)), Some(file)) =
            (&mut self.reference, &self.picture, &self.file)
        {
            reference.name = path_name(file);
            reference.texture = texture.clone();
            reference.detail =
                (texture.size()[0] < image.pixels.width() as usize).then(|| image.clone());
            reference.size = [image.pixels.width(), image.pixels.height()];
            reference.canvas = self.canvas.clone();
            self.load_file(path, TransitionStyle::Instant, true);
        }
    }

    fn image_stage(&mut self, ui: &mut egui::Ui, quiet: bool) {
        if self.slideshow.is_none() {
            self.selection_bar(ui);
        }
        let Some(reference) = &self.reference else {
            self.animation_controls(ui.ctx(), ui.available_rect_before_wrap());
            self.image_pane(ui, quiet);
            return;
        };
        let input = !native_menu::text_focused(ui.ctx())
            && !self.image_dialog_open()
            && !self.settings_open
            && !egui::Popup::is_any_open(ui.ctx());
        let held =
            input && ui.input(|i| i.focused && i.modifiers.is_none() && i.key_down(egui::Key::B));
        // The outgoing texture is still on screen until decoding succeeds.
        // Rapid requests carry the same texture and its original label.
        let displayed_name = match &self.transition {
            Some(previous) if self.picture.is_none() => previous.name.clone(),
            _ => self.file.as_deref().map(path_name).unwrap_or_default(),
        };
        let compare_bar::Response {
            swap,
            overlay,
            keep,
            end,
        } = compare_bar::show(
            ui,
            &reference.name,
            &displayed_name,
            self.browse.swapped,
            held,
            self.picture.is_some() && self.image_position().is_some_and(|(_, n)| n > 1),
        );
        self.browse.swapped ^= swap;
        if end {
            self.reference = None;
            self.image_pane(ui, quiet);
            return;
        }
        if keep {
            self.keep_winner();
        }
        ui.columns(2, |columns| {
            let [a, b] = columns else { return };
            let split = (a.max_rect().right() + b.max_rect().left()) * 0.5;
            let (left, right) = if self.browse.swapped { (b, a) } else { (a, b) };
            left.painter().vline(
                split,
                left.max_rect().y_range(),
                left.visuals().widgets.noninteractive.bg_stroke,
            );
            let left_active = input
                && left.input(|i| {
                    i.pointer
                        .press_origin()
                        .or(i.pointer.hover_pos())
                        .is_some_and(|p| left.max_rect().contains(p))
                });
            if overlay {
                self.reference_pane(left, false);
                self.reference_pane(right, false);
            } else if left_active {
                self.reference_pane(left, input);
                self.image_pane(right, quiet);
            } else {
                self.image_pane(right, quiet);
                self.reference_pane(left, input);
            }
        });
        if input
            && !overlay
            && self.picture.is_some()
            && let Some(reference) = &self.reference
        {
            self.canvas.linked_lens(ui, &reference.canvas);
            reference.canvas.linked_lens(ui, &self.canvas);
        }
    }

    fn reference_pane(&mut self, ui: &mut egui::Ui, input: bool) {
        let Some(reference) = &mut self.reference else {
            return;
        };
        reference.canvas.sync_view(&self.canvas);
        reference.canvas.preferences(self.extras.appearance.viewing);
        let (response, _, _) = reference.canvas.paint(
            ui,
            reference.texture.id(),
            reference.size,
            None,
            input,
            reference
                .detail
                .as_ref()
                .map(|image| (&image.pixels, reference.texture.size()[0])),
        );
        if input && (response.hovered() || response.dragged()) {
            self.canvas.sync_view(&reference.canvas);
        }
    }

    fn image_pane(&mut self, ui: &mut egui::Ui, quiet: bool) {
        if self.tools.split.is_some() && !self.has_pixel_edits() && self.canvas.angle == 0. {
            self.tools.split = None;
        }
        if self.original_held(ui.ctx()) {
            self.show_original(ui);
            return;
        }
        if let Some((image, texture)) = &self.picture {
            if let Some(show) = &mut self.slideshow {
                show.paint_backdrop(ui, &image.pixels);
                self.canvas.slide_motion = show.motion(ui);
            }
            let progress = self.transition.as_ref().and_then(|transition| {
                transition.started.map(|start| {
                    if ui.style().animation_time == 0. {
                        return 1.;
                    }
                    ((ui.input(|input| input.time) - start)
                        / if self.slideshow.is_some() { 0.24 } else { 0.16 })
                        as f32
                })
            });
            if progress.is_some_and(|progress| progress >= 1.) {
                self.transition = None;
            }
            let transition = self
                .transition
                .as_ref()
                .zip(progress)
                .map(|(state, progress)| {
                    ui.ctx().request_repaint();
                    canvas::Transition {
                        style: state.style,
                        opaque: state.opaque,
                        previous: &state.previous,
                        texture: state.texture.id(),
                        size: state.size,
                        progress,
                        forward: state.forward,
                    }
                });
            let canvas_input_allowed = !native_menu::text_focused(ui.ctx())
                && !self.image_dialog_open()
                && !self.settings_open
                && !egui::Popup::is_any_open(ui.ctx());
            let inventory = self.adjustments_visible(ui.ctx()) && self.crop.is_none();
            let display = if inventory {
                self.edit_history
                    .editable
                    .as_mut()
                    .and_then(|(_, s)| s.selection.peek_texture(ui.ctx(), true))
                    .unwrap_or(texture.id())
            } else {
                texture.id()
            };
            self.canvas.preferences(self.extras.appearance.viewing);
            self.canvas.smooth = self.extras.appearance.smooth
                && self.reference.is_none()
                && self.tools.split.is_none();
            let holding_menu = self.canvas.holding_menu();
            let picking = canvas_input_allowed && self.picking_color(ui);
            let inspecting = self.tools.magnifier.active()
                && view_tools::Tool::Magnifier.enabled(self)
                && !self.image_dialog_open()
                && !self.settings_open
                && !picking;
            let (canvas, menu_point, swipe) = self.canvas.paint(
                ui,
                display,
                [image.pixels.width(), image.pixels.height()],
                transition,
                canvas_input_allowed && !picking && !inspecting,
                (display == texture.id()
                    && texture.size()[0] < image.pixels.width() as usize
                    && self.animation.as_ref().is_none_or(|a| a.paused))
                .then_some((&image.pixels, texture.size()[0])),
            );
            if inventory
                && let Some((_, session)) = &self.edit_history.editable
                && let Some(rect) = self.canvas.upright_frame()
            {
                let (w, h) = canvas::oriented_size(
                    session.preview.pixels.dimensions(),
                    session.selection.angle(),
                );
                session.selection.hover_outline(ui, rect, [w, h], true);
            }
            if self.transition.is_none()
                && self.browse.loading_since.is_some()
                && self.reference.is_none()
                && self.slideshow.is_none()
            {
                let t = if ui.style().animation_time == 0. {
                    1.
                } else {
                    self.caption_since.elapsed().as_secs_f32() / 0.125
                };
                if t < 1. {
                    ui.painter().rect_filled(
                        canvas.rect,
                        0,
                        crate::theme::canvas(ui.ctx()).gamma_multiply((1. - t).powi(2)),
                    );
                    ui.ctx().request_repaint();
                } else {
                    self.browse.loading_since = None;
                }
            }
            if let Some(focus) = &mut self.tools.focus
                && self.animation.is_none()
                && self.transition.is_none()
                && self.tools.split.is_none()
                && self.slideshow.is_none()
            {
                focus.show(ui, &self.canvas, canvas.rect, image);
            }
            let pixel_size = [image.pixels.width(), image.pixels.height()];
            self.paint_split(ui, canvas.rect, canvas_input_allowed);
            let has_status_bar =
                self.slideshow.is_none() && !quiet && self.layout != Layout::FloatingControls;
            if self.slideshow.is_some() {
                self.slide_caption(ui, canvas.rect);
            } else {
                self.image_caption(ui, canvas.rect, has_status_bar && !self.tools.review.active);
            }
            self.paint_hud(ui, canvas.rect);
            if canvas_input_allowed
                && !inspecting
                && !picking
                && self.reference.is_none()
                && self.slideshow.is_none()
                && !self.tools.info
                && self.tools.split.is_none()
                && self.tools.focus.is_none()
            {
                self.canvas.suggest_fit(
                    ui,
                    canvas.rect,
                    pixel_size,
                    self.caption_since.elapsed().as_secs_f32(),
                );
            }
            if picking {
                self.color_picker(ui, &canvas);
            }
            if inspecting && let Some((photo, _)) = &self.picture {
                self.tools.magnifier.paint(
                    ui,
                    &self.canvas,
                    canvas.rect,
                    egui::Rect::NOTHING,
                    photo,
                    Default::default(),
                );
            }
            if !inspecting
                && canvas.drag_started_by(egui::PointerButton::Primary)
                && ui.input(|i| i.modifiers.alt && !i.any_touches())
                && !self.in_archive()
            {
                self.drag_original();
            }
            if let Some(show) = &mut self.slideshow {
                // Clicking the photo focuses it. Space should still operate playback,
                // while Tab users can activate a focused player button normally.
                show.controls.canvas = Some(canvas.id);
            }
            let menu_id = egui::Popup::default_response_id(&canvas);
            self.tools.image_menu_id = Some(menu_id);
            let keyboard_open = canvas_input_allowed
                && canvas.has_focus()
                && ui.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, egui::Key::F10));
            if canvas.clicked_by(egui::PointerButton::Secondary) && menu_point.is_none() {
                egui::Popup::close_id(ui.ctx(), menu_id);
            } else {
                if keyboard_open || menu_point.is_some() {
                    self.image_menu_anchor = menu_point;
                    egui::Popup::open_id(ui.ctx(), menu_id);
                }
                let keyboard_menu =
                    self.image_menu_anchor.is_none() && egui::Popup::is_id_open(ui.ctx(), menu_id);
                // A platform can also emit a click on finger-up. Consume the
                // opening gesture, then allow the next tap to choose a command.
                egui::Popup::menu(&canvas)
                    .open_memory(None)
                    .at_position(self.image_menu_anchor.unwrap_or(canvas.rect.center()))
                    .close_behavior(if holding_menu {
                        egui::PopupCloseBehavior::IgnoreClicks
                    } else {
                        egui::PopupCloseBehavior::CloseOnClickOutside
                    })
                    .frame(crate::theme::menu_frame(ui.style()))
                    .style(crate::theme::menu_style)
                    .show(|ui| {
                        // Let the popup shift above its anchor before limiting the list to a scroll area.
                        let height = (ui.ctx().content_rect().height() - 24.).max(60.);
                        ui.set_max_height(height);
                        egui::ScrollArea::vertical()
                            .max_height(height)
                            .show(ui, |ui| {
                                if keyboard_open {
                                    crate::chrome::focus_first_menu_item(ui);
                                }
                                self.image_context_menu(ui);
                            });
                    });
                if keyboard_menu
                    && !egui::Popup::is_id_open(ui.ctx(), menu_id)
                    && ui.input(|input| input.key_pressed(egui::Key::Escape))
                {
                    canvas.request_focus();
                }
            }
            if let Some(direction) = swipe
                && !canvas.secondary_clicked()
                && !egui::Popup::is_any_open(ui.ctx())
            {
                self.navigate(direction == canvas::Swipe::Next);
            }
        } else if let Some(transition) = &self.transition {
            let view = ui.available_rect_before_wrap();
            transition
                .previous
                .paint_still(ui, transition.texture.id(), transition.size);
            if let Some(since) = self.browse.loading_since {
                if let Some(delay) = LOADING_DELAY.checked_sub(since.elapsed()) {
                    ui.ctx().request_repaint_after(delay);
                } else {
                    let center = view.center_top() + egui::vec2(0., 30.);
                    if let Some(progress) = self.browse.download {
                        let galley = ui.painter().layout_no_wrap(
                            progress.label(),
                            egui::FontId::proportional(14.),
                            ui.visuals().text_color(),
                        );
                        let pos = center + egui::vec2(19., -galley.size().y / 2.);
                        let pill = egui::Rect::from_min_size(pos, galley.size())
                            .expand2(egui::vec2(10., 7.));
                        ui.painter().rect_filled(pill, 10, ui.visuals().window_fill);
                        ui.painter().galley(pos, galley, ui.visuals().text_color());
                    }
                    ui.painter()
                        .circle_filled(center, 16., ui.visuals().window_fill);
                    egui::Spinner::new()
                        .paint_at(ui, egui::Rect::from_center_size(center, Vec2::splat(20.)));
                }
            }
        } else if quiet && !self.error && !self.loading {
            let (_, canvas) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click());
            egui::Popup::context_menu(&canvas)
                .frame(crate::theme::menu_frame(ui.style()))
                .style(crate::theme::menu_style)
                .show(|ui| {
                    self.open_actions(ui);
                    if crate::chrome::menu_item(
                        ui,
                        crate::chrome::Icon::Fullscreen,
                        "Exit Full Screen",
                        true,
                        "Esc",
                    ) {
                        self.toggle_fullscreen(ui.ctx());
                    }
                });
        } else {
            let show_news = !self.loading
                && self.file.is_none()
                && self.slideshow.is_none()
                && !self.settings_open
                && !self.image_dialog_open()
                && self.news.on_start_screen();
            if show_news {
                let bottom = if self.layout == Layout::FloatingControls {
                    72.
                } else {
                    8.
                };
                let height = (ui.available_height() - bottom).max(80.);
                egui::ScrollArea::vertical()
                    .id_salt("welcome-scroll")
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(12.);
                        ui.vertical_centered(|ui| {
                            self.open_prompt(ui);
                            ui.add_space(16.);
                            match whats_new::card(ui, true) {
                                whats_new::Action::Dismiss => self.news = whats_new::Notice::Hidden,
                                whats_new::Action::Language => {
                                    self.settings_tab = SettingsTab::Interface;
                                    self.settings_open = true;
                                }
                                whats_new::Action::None => {}
                            }
                        });
                    });
            } else {
                if self.loading || self.file.is_some() {
                    ui.add_space((ui.available_height() * 0.5 - 74.).max(0.));
                }
                ui.vertical_centered(|ui| {
                    if self.loading {
                        ui.add(egui::Spinner::new().size(24.));
                        if let Some(progress) = self.browse.download {
                            ui.strong(progress.label());
                        } else {
                            ui.strong(tr("Opening image…"));
                        }
                        if let Some(path) = &self.file {
                            ui.add(
                                egui::Label::new(egui::RichText::new(path_name(path)).weak())
                                    .truncate(),
                            );
                        }
                    } else if self.error
                        && self.file.is_none()
                        && self
                            .folder
                            .as_deref()
                            .is_some_and(crate::archive::is_archive)
                    {
                        ui.label(tr(&self.status));
                        if ui
                            .add(ActionButton::new(Glyph::Folder, "Open ZIP…"))
                            .clicked()
                        {
                            self.pick(PickKind::Archive);
                        }
                    } else if self.error && self.file.is_some() {
                        ui.label(tr(&self.status));
                        if ui.add(ActionButton::new(Glyph::Refresh, "Retry")).clicked()
                            && let Some(p) = self.file.clone()
                        {
                            self.open_file(p);
                        }
                    } else {
                        self.welcome(ui);
                    }
                });
            }
        }
    }

    fn open_prompt(&mut self, ui: &mut egui::Ui) {
        ui.image((self.app_icon.id(), Vec2::splat(76.)));
        ui.add_space(8.);
        let open = ActionButton::new(Glyph::Image, "Open an image").active(true);
        if ui.add(open).clicked() {
            self.pick(PickKind::Image);
        }
        ui.label(RichText::new(tr("or drop it here")).size(12.));
    }

    fn image_edit_tools(&self) -> crate::chrome::EditTools {
        crate::chrome::EditTools {
            enabled: self.can_transform_image(),
            can_undo: self.edit_history.can_undo(),
            can_redo: self.edit_history.can_redo(),
            can_revert: self.has_pixel_edits() || self.canvas.angle != 0.,
            can_reedit: self.can_reedit(),
            can_copy_edits: self.can_copy_edits(),
            can_paste_edits: self.can_transform_image() && !self.copied_edits.is_empty(),
            bediz: match self.bediz {
                None => crate::chrome::BedizCommand::Unavailable,
                Some(false) => crate::chrome::BedizCommand::Clipboard { busy: self.copying },
                Some(true) => crate::chrome::BedizCommand::File {
                    can_open_original: !self.in_archive()
                        && self.file.as_deref().is_some_and(bediz_original_supported)
                        && !self.has_pixel_edits(),
                },
            },
        }
    }

    fn apply_image_edit(&mut self, ctx: &egui::Context, action: crate::chrome::EditAction) {
        use crate::chrome::EditAction;

        egui::Popup::close_all(ctx);
        match action {
            EditAction::LightColor => self.start_light_color(ctx),
            EditAction::Crop => self.start_crop(ctx),
            EditAction::Perspective => self.start_perspective(ctx),
            EditAction::History => self.open_history(ctx),
            EditAction::EditArea => self.start_adjust(ctx, false),
            EditAction::Reedit => self.reedit(ctx),
            EditAction::CopyEdits => self.copy_edits(),
            EditAction::PasteEdits => self.paste_edits(ctx),
            EditAction::Resize => {
                self.stop_slideshow(ctx);
                self.open_export(ExportKind::Resize);
            }
            EditAction::FlipHorizontal => self.flip_image(ctx, true),
            EditAction::FlipVertical => self.flip_image(ctx, false),
            EditAction::Undo | EditAction::Redo => {
                let redo = matches!(action, EditAction::Redo);
                if let Some(crop) = &mut self.crop {
                    crop.selection.step_area(ctx, redo);
                } else {
                    self.step_edit_history(redo);
                }
            }
            EditAction::Revert => self.tools.reset = self.image_edit_tools().can_revert,
            EditAction::OpenInBediz { rendered } => self.edit(ctx, rendered),
            EditAction::CopyToBediz => self.copy(ctx, true),
        }
    }

    fn open_actions(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, menu_item, submenu};

        submenu(ui, Icon::OpenFolder, "Open", |ui| {
            let open = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::O,
            ));
            for target in OpenTarget::ALL {
                let (icon, hint) = match target {
                    OpenTarget::Image => (Icon::OpenImage, open.as_str()),
                    OpenTarget::Folder => (Icon::OpenFolder, ""),
                    OpenTarget::Zip => (Icon::Archive, ""),
                    OpenTarget::Project | OpenTarget::EditProject => (Icon::File, ""),
                };
                if menu_item(ui, icon, target.label(), target.enabled(self), hint) {
                    self.pick(target.picker());
                }
            }
            let paste = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::V,
            ));
            if menu_item(ui, Icon::Copy, "From Clipboard", self.can_paste(), &paste) {
                self.paste_image(ui.ctx());
            }
            ui.separator();
            if !self.browse.private
                && !self.recents.paths().is_empty()
                && menu_item(ui, Icon::OpenImage, "Recently viewed", true, "")
            {
                self.tools.recents = true;
            }
            self.recent_actions(ui);
        });
    }

    fn recent_actions(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, submenu};

        let recent = submenu(ui, Icon::OpenImage, "Recent Images", |ui| {
            ui.set_width(228.);
            ui.horizontal(|ui| {
                for (forward, g, label) in [
                    (false, Glyph::Previous, "Back"),
                    (true, Glyph::Next, "Forward"),
                ] {
                    if ui
                        .add_enabled(self.can_travel(forward), ActionButton::new(g, tr(label)))
                        .clicked()
                    {
                        ui.close();
                        self.travel(forward);
                    }
                }
            });
            // Keep history controls reachable even with twelve recents in a short window.
            let chosen = egui::ScrollArea::vertical()
                .max_height((ui.ctx().content_rect().height() - 140.).max(64.))
                .show(ui, |ui| {
                    let mut available = (!self.browse.private)
                        .then(|| self.recents.available(ui.ctx()))
                        .into_iter()
                        .flatten()
                        .peekable();
                    if available.peek().is_none() {
                        ui.weak(tr("No recent images available"));
                    }
                    for path in available {
                        if ui
                            .add(ActionButton::row(Glyph::Image, &path_name(path)))
                            .on_hover_text(work::display_name(path.as_os_str()))
                            .clicked()
                        {
                            return Some(path.to_owned());
                        }
                    }
                    None
                })
                .inner;
            ui.separator();
            if ui
                .add(ActionButton::new(Glyph::Trash, "Clear Recent Images"))
                .clicked()
            {
                self.clear_recents();
                ui.close();
            }
            if ui
                .checkbox(&mut self.browse.private, tr("Private browsing"))
                .changed()
            {
                self.disk_cache
                    .configure(self.extras.appearance.viewing.cache_mb, self.browse.private);
            }
            chosen
        });
        if let Some(path) = recent.flatten() {
            egui::Popup::close_all(ui.ctx());
            self.open_input(ui.ctx(), vec![path]);
        }
    }

    fn saved_edit_menu(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::Icon;
        let actions = self.saved_edit_actions();
        if actions.iter().any(Option::is_some) {
            ui.separator();
            crate::chrome::submenu(ui, Icon::Save, "Saved Edit", |ui| {
                for action in actions.into_iter().flatten() {
                    action.item(self, ui);
                }
            });
        }
    }

    fn file_actions(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, menu_item};

        if ui.ctx().content_rect().height() < 500. {
            ui.spacing_mut().item_spacing.y = 0.;
        }
        self.open_actions(ui);
        ui.separator();
        let shortcut = |modifiers, key| {
            ui.ctx()
                .format_shortcut(&egui::KeyboardShortcut::new(modifiers, key))
        };
        let save = shortcut(egui::Modifiers::COMMAND, egui::Key::S);
        let save_as = shortcut(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::S,
        );
        let print = shortcut(egui::Modifiers::COMMAND, egui::Key::P);
        if menu_item(
            ui,
            Icon::Save,
            "Save Image",
            self.can_save_image() || self.pasted(),
            &save,
        ) {
            self.confirm_save_image();
        }
        let has_picture = self.picture.is_some();
        if menu_item(
            ui,
            Icon::SaveAs,
            "Save As…",
            has_picture && !self.saving_image && self.picker.is_none(),
            &save_as,
        ) {
            self.open_export(ExportKind::SaveAs);
        }
        if self.can_save_project() && menu_item(ui, Icon::SaveAs, edit_project::SAVE, true, "") {
            self.pick(PickKind::EditSave);
        }
        if self.extras.export.is_some()
            && menu_item(
                ui,
                Icon::SaveAs,
                "Quick export…",
                has_picture && !self.saving_image,
                "",
            )
        {
            self.quick_export();
        }
        if menu_item(
            ui,
            Icon::Print,
            "Print…",
            has_picture && !self.printing,
            &print,
        ) {
            self.print_image(ui.ctx());
        }
    }

    fn copy_image_action(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, menu_item};

        let can_copy = self.picture.is_some() && !self.copying;
        let copy = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::C,
        ));
        if menu_item(ui, Icon::Copy, "Copy Image", can_copy, &copy) {
            self.copy(ui.ctx(), false);
        }
    }

    fn copy_actions(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, menu_item};
        self.copy_image_action(ui);
        let can_copy = self.picture.is_some() && !self.copying;
        if menu_item(ui, Icon::Copy, "Copy for Sharing", can_copy, "2048 px") {
            self.copy_for_sharing(ui.ctx());
        }
        if menu_item(ui, Icon::CopyResized, "Copy Resized…", can_copy, "") {
            self.open_export(ExportKind::Copy);
        }
    }

    fn image_context_menu(&mut self, ui: &mut egui::Ui) {
        use crate::chrome::{Icon, menu_item};

        ui.set_min_width(204.);
        let editable = self.can_transform_image() && self.slideshow.is_none();
        if editable {
            self.edit_image_menu(ui, MenuScope::Image);
            if !self.image_dialog_open() && menu_item(ui, Icon::Collage, "Add to Collage", true, "")
            {
                self.add_current_to_collage(ui.ctx());
                return;
            }
        }
        if !self.copying {
            self.copy_image_action(ui);
        }
        if self.slideshow.is_some() {
            if menu_item(ui, Icon::Stop, "End Slideshow", true, "Esc") {
                self.stop_slideshow(ui.ctx());
            }
        } else {
            if self.file.is_some() {
                self.pick_action(ui);
                if self.reference.is_some()
                    || self.image_position().is_some_and(|(_, count)| count > 1)
                {
                    let compare = if self.reference.is_some() {
                        "End Compare"
                    } else {
                        "Compare Side by Side"
                    };
                    if menu_item(ui, Icon::Compare, compare, true, self.bindings.label("C")) {
                        self.toggle_comparison();
                    }
                }
            }
            if let Some(animation) = &self.animation
                && !self.has_pixel_edits()
            {
                let label = if animation.paused {
                    "Play Animation"
                } else {
                    "Pause Animation"
                };
                if menu_item(ui, Icon::Play, label, true, "Space") {
                    self.toggle_animation();
                }
            }
        }
        ui.separator();
        self.view_menu(ui, MenuScope::Image);
        if view_tools::Tool::Adjustments.enabled(self) {
            view_tools::Tool::Adjustments.item(self, ui);
        }
        if self.file.is_some() {
            self.properties_action(ui);
        }
        if editable && (self.edit_history.can_undo() || self.edit_history.can_redo()) {
            ui.separator();
            self.history_actions(ui, MenuScope::Image);
        }
    }
}

fn image_details(
    ui: &mut egui::Ui,
    info: &ImageMetadata,
    dimensions: Option<[u32; 2]>,
    format: &str,
) {
    let bytes = bytes_label(info.byte_len);
    ui.columns(2, |columns| {
        panel_ui::stat(&mut columns[0], "Format", format);
        panel_ui::stat(&mut columns[1], "File size", &bytes);
    });
    ui.add_space(5.);
    if let Some([width, height]) = dimensions {
        panel_ui::detail(ui, "Dimensions", &format!("{width} × {height} px"));
    }
    if let Some(modified) = info.modified {
        let date: chrono::DateTime<chrono::Local> = modified.into();
        panel_ui::detail(ui, "Modified", &date.format("%Y-%m-%d %H:%M").to_string());
    }
}

fn post(tx: mpsc::Sender<Reply>, ctx: egui::Context) -> impl Fn(Reply) + Clone {
    move |reply| {
        if tx.send(reply).is_ok() {
            ctx.request_repaint();
        }
    }
}

fn transition_picker(ui: &mut egui::Ui, id: &str, selected: &mut TransitionStyle) {
    egui::ComboBox::from_id_salt(id)
        .width(86.)
        .selected_text(tr(selected.label()))
        .show_ui(ui, |ui| {
            for style in TransitionStyle::ALL {
                ui.selectable_value(selected, style, tr(style.label()));
            }
        });
}

fn neighbor_index(index: usize, count: usize, forward: bool, repeat: bool) -> Option<usize> {
    match (forward, index) {
        (true, i) if i + 1 < count => Some(i + 1),
        (false, i) if i > 0 => Some(i - 1),
        (true, _) if repeat && count > 1 => Some(0),
        (false, _) if repeat && count > 1 => Some(count - 1),
        _ => None,
    }
}

pub(crate) fn scaled(image: &RgbaImage, maximum: u32) -> RgbaImage {
    let ratio = f64::from(maximum) / f64::from(image.width().max(image.height()));
    let dimension = |size| (f64::from(size) * ratio).round().max(1.) as u32;
    image::imageops::thumbnail(image, dimension(image.width()), dimension(image.height()))
}

fn load_texture(ctx: &egui::Context, label: &str, pixels: &RgbaImage) -> egui::TextureHandle {
    ctx.load_texture(
        label,
        egui::ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            pixels.as_raw(),
        ),
        egui::TextureOptions::LINEAR,
    )
}

fn absolute(path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir().map_or_else(|_| path.clone(), |folder| folder.join(&path))
    }
}

fn path_name(path: &Path) -> String {
    if path.as_os_str().is_empty() {
        return tr("Clipboard image").to_owned();
    }
    work::display_name(path.file_name().unwrap_or(path.as_os_str()))
}

fn bytes_label(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MiB", bytes as f64 / 1_048_576.)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.)
    } else {
        format!("{bytes} bytes")
    }
}

fn bediz_original_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|part| part.to_str())
        .is_some_and(|ext| {
            [
                "png", "jpg", "jpeg", "bmp", "tif", "tiff", "gif", "webp", "heic", "heif",
            ]
            .iter()
            .any(|candidate| ext.eq_ignore_ascii_case(candidate))
        })
}

#[cfg(target_os = "macos")]
fn reveal_label() -> &'static str {
    "Reveal in Finder"
}
#[cfg(target_os = "windows")]
fn reveal_label() -> &'static str {
    "Reveal in Explorer"
}

#[cfg(mac_app_store)]
fn reveal(path: &Path) -> Result<(), String> {
    let url = objc2_foundation::NSURL::from_file_path(path).ok_or("Invalid image path.")?;
    objc2_app_kit::NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&objc2_foundation::NSArray::from_slice(&[&*url]));
    Ok(())
}

#[cfg(all(target_os = "macos", not(mac_app_store)))]
fn reveal(path: &Path) -> Result<(), String> {
    std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Cannot reveal file: {e}"))
}
#[cfg(target_os = "windows")]
fn reveal(path: &Path) -> Result<(), String> {
    use windows::{
        Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems},
        core::HSTRING,
    };
    let name = HSTRING::from(path.as_os_str());
    // SAFETY: ILCreateFromPathW returns an owned, absolute PIDL. With no
    // children the shell selects the item itself in its parent directory.
    unsafe {
        let item = ILCreateFromPathW(&name);
        if item.is_null() {
            return Err("Cannot reveal file".into());
        }
        let result = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        result.map_err(|e| format!("Cannot reveal file: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skipped_online_preview_and_stale_folder_reply_do_not_open_an_image() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.preview_folder_image = true;
        let path = PathBuf::from("cloud/photo.png");
        v.entries.push(Entry::selected(path.clone()));
        v.sender
            .send(Reply::FolderPreview(v.folder_request, None))
            .unwrap();
        v.sender
            .send(Reply::FolderPreview(
                v.folder_request.wrapping_sub(1),
                Some(path),
            ))
            .unwrap();
        v.receive(&ctx);
        assert!(!v.loading && v.file.is_none());
        assert_eq!(v.entries.len(), 1);
    }

    #[test]
    fn revisiting_a_photo_skips_resampling_only_for_the_exact_decoded_image() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let photo = || {
            Arc::new(Decoded {
                pixels: RgbaImage::from_pixel(180, 100, image::Rgba([180, 90, 45, 255])),
                format: "PNG".into(),
            })
        };
        let first = Loaded::from_file(photo(), 40, None, &[]);
        assert!(first.preview.is_some() && first.opaque);
        let id = v.texture(&ctx, &first).id();
        let tickets = v.textures.iter().map(Arc::downgrade).collect::<Vec<_>>();
        let repeat = Loaded::from_file(first.image.clone(), 40, None, &tickets);
        assert!(repeat.preview.is_none() && repeat.opaque);
        v.textures.clear();
        assert_eq!(v.texture(&ctx, &repeat).id(), id);
        assert!(
            Loaded::from_file(first.image.clone(), 40, None, &tickets)
                .preview
                .is_some()
        );
        let _ = v.texture(&ctx, &first);
        let tickets = v.textures.iter().map(Arc::downgrade).collect::<Vec<_>>();
        let replacement = Loaded::from_file(photo(), 40, None, &tickets);
        assert!(replacement.preview.is_some() && replacement.reused.is_none());
    }

    #[test]
    fn texture_reuse_does_not_pin_decoded_photos() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let loaded = Loaded::new(
            Arc::new(Decoded {
                pixels: RgbaImage::new(60, 40),
                format: "PNG".into(),
            }),
            40,
        );
        let weak = Arc::downgrade(&loaded.image);
        let first = v.texture(&ctx, &loaded);
        assert_eq!(first.id(), v.texture(&ctx, &loaded).id());
        drop(loaded);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn preload_tracks_direction_and_wraps_without_repeating_current() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let photos = ["a", "b", "c", "d", "e"].map(PathBuf::from);
        v.entries = photos.iter().cloned().map(Entry::selected).collect();
        v.file = Some(photos[2].clone());
        v.preload_forward = false;
        assert_eq!(v.preload_order(), [1, 0, 3].map(|i| photos[i].clone()));
        v.preload_forward = true;
        assert_eq!(v.preload_order(), [3, 4, 1].map(|i| photos[i].clone()));
        v.file = Some(photos[4].clone());
        v.loop_browsing = false;
        assert_eq!(v.preload_order(), vec![photos[3].clone()]);
        v.loop_browsing = true;
        assert_eq!(v.preload_order(), [0, 1, 3].map(|i| photos[i].clone()));
        v.entries.truncate(1);
        v.file = Some(photos[0].clone());
        assert!(v.preload_order().is_empty());
    }

    #[test]
    fn progressive_preview_is_display_only_preserves_size_and_rejects_stale_or_failed_loads() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.image_request = 8;
        v.loading = true;
        let proxy = |token| Reply::Preview(token, ([6000, 4000], RgbaImage::new(90, 60)));
        v.sender.send(proxy(7)).unwrap();
        v.receive(&ctx);
        assert!(v.transition.is_none());
        v.sender.send(proxy(8)).unwrap();
        v.receive(&ctx);
        assert!(v.picture.is_none() && v.loading);
        assert_eq!(v.transition.as_ref().unwrap().size, [6000, 4000]);
        v.sender
            .send(Reply::Image(8, Err("incomplete".to_owned())))
            .unwrap();
        v.sender.send(proxy(8)).unwrap();
        v.receive(&ctx);
        assert!(v.picture.is_none() && v.transition.is_none() && v.error && !v.loading);
    }

    #[test]
    fn large_gallery_only_dispatches_visible_work_and_respects_texture_budget() {
        for dpi in [1., 1.5, 2., 3.] {
            for extent in [
                egui::vec2(680., 420.),
                egui::vec2(1920., 1080.),
                egui::vec2(3840., 2160.),
                egui::vec2(7680., 4320.),
            ] {
                for scale in [0.85, 1., 1.35, 2.5] {
                    let (n, edge) = thumbnail_budget(extent, scale, dpi);
                    assert!(n * 4 * (edge as usize).pow(2) <= 128 * 1024 * 1024);
                }
            }
        }
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        v.entries = (0..25000)
            .map(|i| Entry::selected(dir.path().join(format!("frame-{i:05}.png"))))
            .collect();
        for index in [0, 1, 2, 17999, 18000, 24998, 24999] {
            v.file = Some(v.entries[index].path.clone());
            assert_eq!(v.image_position(), Some((index + 1, 25000)));
        }
        v.toggle_grid();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(950., 610.),
            )),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| v.workspace(ctx));
        assert!(out.shapes.len() < 1000);
        let pending = &v.thumbnails.pending;
        assert!(pending.iter().all(Option::is_some));
        assert_ne!(pending[0], pending[1]);
        assert!(
            pending
                .iter()
                .flatten()
                .all(|p| v.entries[24900..].iter().any(|e| e.path == *p))
        );
    }
    #[test]
    fn thumbnail_workers_do_not_duplicate_requests_and_cache_successes_and_failures() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("ok.png");
        let bad = dir.path().join("bad.png");
        image::RgbaImage::new(80, 64).save(&p).unwrap();
        std::fs::write(&bad, b"not a photo").unwrap();
        v.request_thumbnails(vec![p.clone(), p.clone(), bad.clone()]);
        assert_eq!(
            v.thumbnails.pending,
            [Some(p.clone()), Some(bad.clone()), None]
        );
        let start = Instant::now();
        while v.thumbnails.pending.iter().any(Option::is_some) {
            v.receive(&ctx);
            std::thread::sleep(Duration::from_millis(1));
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        assert!(v.thumbnails.images[&p].texture.is_ok());
        assert!(matches!(
            v.thumbnails.images[&bad].texture,
            Err(Unavailable::Failed)
        ));
        v.request_thumbnails(vec![p, bad]);
        assert_eq!(v.thumbnails.pending, [None, None, None]);
    }
    #[test]
    fn strip_shows_only_images_and_rechecks_position_after_resort() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("Subfolder")).unwrap();
        for n in 0..80 {
            std::fs::File::create(dir.path().join(format!("frame{n}.png"))).unwrap();
        }
        v.entries = work::folder(dir.path()).unwrap();
        v.file = Some(dir.path().join("frame61.png"));
        assert_eq!(v.current_index(), Some(62));
        v.entries[1..].reverse();
        assert_eq!(v.current_index(), Some(19));
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(680., 420.),
            )),
            ..Default::default()
        };
        let render = |v: &mut Viewer| {
            ctx.run(input.clone(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| v.quick_strip(ui));
            })
        };
        let shows = |out: &egui::FullOutput, label: &str| {
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text==label))
        };
        assert!(shows(&render(&mut v), "frame61.png"));
        v.file = Some(dir.path().join("frame79.png"));
        v.focus_strip = true;
        let start = render(&mut v);
        assert!(shows(&start, "frame79.png"));
        assert!(!shows(&start, "Subfolder"));
    }

    #[test]
    fn language_switch_translates_settings_and_keeps_user_paths() {
        check_settings_at_height(640.);
        check_settings_at_height(420.);
    }

    fn check_settings_at_height(height: f32) {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        let file = PathBuf::from("File/Settings.jpg");
        v.file = Some(file.clone());
        for &lang in crate::i18n::Language::ALL {
            lang.activate();
            crate::theme::install_ui_font(&ctx, false);
            let title = tr("Settings");
            assert!(lang.is_english() || title != "Settings");
            let render = || egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(680., height),
                )),
                ..Default::default()
            };
            let _ = ctx.run(render(), |ctx| v.settings(ctx));
            let out = ctx.run(render(), |ctx| v.settings(ctx));
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text==title))
            );
            for old in ["Updates", "Check for Updates", "What’s new"] {
                assert!(!out.shapes.iter().any(
                    |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text==tr(old))
                ));
            }
            for tab in ["Interface", "Playback", "About Seyir", "Done"] {
                let text = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.job.text == tr(tab) => {
                            Some((t, s.clip_rect))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("Missing {lang:?} control {tab}"));
                assert!(
                    text.1
                        .expand(1.)
                        .contains_rect(text.0.visual_bounding_rect()),
                    "{lang:?} {tab} does not fit: {:?} in {:?}",
                    text.0.visual_bounding_rect(),
                    text.1
                );
            }
            assert_eq!(v.file.as_ref(), Some(&file));
        }
        crate::i18n::Language::English.activate();
    }

    #[test]
    fn thumbnail_shortcut_preserves_layout_and_respects_modals() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        v.layout = Layout::FloatingControls;
        v.browser = false;
        let press = |v: &mut Viewer, repeat| {
            let mut input = egui::RawInput::default();
            input.events.push(egui::Event::Key {
                key: egui::Key::T,
                physical_key: None,
                pressed: true,
                repeat,
                modifiers: egui::Modifiers::NONE,
            });
            if !repeat {
                input.events.insert(
                    0,
                    egui::Event::Key {
                        key: egui::Key::T,
                        physical_key: None,
                        pressed: false,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                );
            }
            let _ = ctx.run(input, |ctx| v.shortcuts(ctx));
        };
        assert!(!v.strip_visible());
        press(&mut v, false);
        assert!(v.strip_visible() && !v.browser);
        press(&mut v, true);
        assert!(v.strip_visible());
        v.settings_open = true;
        press(&mut v, false);
        assert!(v.strip_visible());
        assert_eq!(v.layout, Layout::FloatingControls);
        v.layout = Layout::Filmstrip;
        v.settings_open = false;
        press(&mut v, false);
        assert!(v.browser);
    }

    #[test]
    fn fullscreen_arrows_browse_neighbors_and_respect_settings() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut viewer = Viewer::new(&creation, OpenQueue::default());
        let folder = tempfile::tempdir().unwrap();
        let first = folder.path().join("1.png");
        let second = folder.path().join("2.png");
        for path in [&first, &second] {
            RgbaImage::new(1, 1).save(path).unwrap();
        }
        viewer.folder = Some(folder.path().to_owned());
        viewer.entries = work::folder(folder.path()).unwrap();
        viewer.file = Some(first.clone());

        let mut press = |key, settings_open| {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .fullscreen = Some(true);
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            viewer.settings_open = settings_open;
            let _ = ctx.run(input, |ctx| viewer.shortcuts(ctx));
            viewer.file.clone().unwrap()
        };
        assert_eq!(press(egui::Key::ArrowRight, false), second);
        assert_eq!(press(egui::Key::ArrowLeft, true), second);
        assert_eq!(press(egui::Key::ArrowLeft, false), first);
    }

    #[test]
    fn opening_a_file_sets_its_window_title_and_the_caption_can_be_recalled() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Portrait 01.png");
        RgbaImage::new(1, 1).save(&path).unwrap();
        let incoming = OpenQueue::default();
        incoming.lock().unwrap().push_back(path);
        let mut viewer = Viewer::new(&creation, incoming);
        let mut app_frame = eframe::Frame::_new_kittest();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            eframe::App::update(&mut viewer, ctx, &mut app_frame);
        });
        assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.iter().any(|cmd|
            matches!(cmd, egui::ViewportCommand::Title(title) if title == "Portrait 01.png — Seyir")));

        viewer.entries = work::folder(folder.path()).unwrap();
        let view = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(680., 420.));
        let mut caption_visible = |age, pos| {
            viewer.caption_since = Instant::now() - Duration::from_secs(age);
            let input = egui::RawInput {
                screen_rect: Some(view),
                events: vec![egui::Event::PointerMoved(pos)],
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| viewer.image_caption(ui, view, false));
            });
            output.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.job.text == "Portrait 01.png · 1 of 1")
            })
        };
        assert!(caption_visible(0, view.center()));
        assert!(!caption_visible(3, view.center()));
        assert!(caption_visible(
            3,
            view.left_bottom() + egui::vec2(20., -20.)
        ));
    }

    #[test]
    fn shuffled_slideshow_visits_each_photo_once_and_retraces_steps() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let folder = tempfile::tempdir().unwrap();
        let incoming = OpenQueue::default();
        incoming.lock().unwrap().push_back(folder.path().to_owned());
        let mut viewer = Viewer::new(&creation, incoming);
        std::fs::create_dir(folder.path().join("subfolder")).unwrap();
        let photos: Vec<_> = (0..6)
            .map(|index| {
                let path = folder.path().join(format!("{index}.png"));
                RgbaImage::new(1, 1).save(&path).unwrap();
                path
            })
            .collect();
        viewer.entries = work::folder(folder.path()).unwrap();
        viewer.file = Some(photos[3].clone());
        viewer.slideshow = Some(Slideshow {
            slide: Default::default(),
            controls: Default::default(),
            current: SlideshowDefaults {
                shuffle: true,
                repeat: false,
                ..Default::default()
            },
            paused: false,
            advance_at: None,
            restore_window: false,
            selection: Vec::new(),
            order: Vec::new(),
        });
        viewer.reset_shuffle();
        assert!(viewer.neighbor(false).is_none());
        let mut seen = vec![photos[3].clone()];
        for _ in 1..photos.len() {
            let next = viewer.neighbor(true).unwrap();
            assert!(photos.contains(&next) && !seen.contains(&next));
            viewer.file = Some(next.clone());
            assert_eq!(viewer.neighbor(false).as_ref(), seen.last());
            seen.push(next);
        }
        assert!(viewer.neighbor(true).is_none());
        std::fs::write(folder.path().join("notes.txt"), []).unwrap();
        viewer.focus_strip = false;
        viewer.focus_folder_file = false;
        viewer
            .sender
            .send(Reply::Folder(
                viewer.folder_request,
                work::folder(folder.path()),
            ))
            .unwrap();
        viewer.receive(&ctx);
        assert_eq!(viewer.slideshow.as_ref().unwrap().order, seen);
        assert!(!viewer.focus_strip && !viewer.focus_folder_file);
        viewer.slideshow.as_mut().unwrap().current.repeat = true;
        assert_eq!(viewer.neighbor(true).as_ref(), seen.first());
        viewer.slideshow = None;
        viewer.file = Some(photos[3].clone());
        assert_eq!(viewer.neighbor(true).as_ref(), Some(&photos[4]));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn precomposed_filename_keeps_its_position_and_navigation() {
        use unicode_normalization::UnicodeNormalization;
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx),
            OpenQueue::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Gökyüzü.png");
        let decomposed = dir.path().join("Gökyüzü.png".nfd().collect::<String>());
        let next = dir.path().join("Sky.png");
        for p in [&decomposed, &next] {
            RgbaImage::new(4, 4).save(p).unwrap();
        }
        v.entries = work::folder(dir.path()).unwrap();
        v.folder = Some(dir.path().to_owned());
        v.file = Some(file.clone());
        assert!(v.scope_has(&file));
        assert_eq!(v.image_position(), Some((1, 2)));
        v.navigate(true);
        assert_eq!(v.file.as_ref(), Some(&next));
        v.navigate(false);
        assert!(crate::work::same_path(v.file.as_deref().unwrap(), &file));
    }
    #[test]
    fn folder_navigation_counts_images_and_loops_independently_of_slideshow() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx);
        let mut viewer = Viewer::new(&creation, OpenQueue::default());
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("subfolder")).unwrap();
        for name in ["2.png", "10.png"] {
            RgbaImage::new(1, 1).save(folder.path().join(name)).unwrap();
        }
        let first = folder.path().join("2.png");
        let last = folder.path().join("10.png");
        viewer.folder = Some(folder.path().into());
        viewer.entries = work::folder(folder.path()).unwrap();
        viewer.file = Some(last.clone());
        viewer.loop_browsing = true;
        assert_eq!(viewer.image_label("10.png"), "10.png · 2 of 2");
        viewer.navigate(true);
        assert_eq!(viewer.file.as_ref(), Some(&first));
        viewer.navigate(false);
        assert_eq!(viewer.file.as_ref(), Some(&last));

        viewer.slideshow = Some(Slideshow {
            slide: Default::default(),
            controls: Default::default(),
            current: SlideshowDefaults {
                repeat: false,
                ..SlideshowDefaults::default()
            },
            paused: false,
            advance_at: None,
            restore_window: false,
            selection: Vec::new(),
            order: Vec::new(),
        });
        assert!(viewer.neighbor(true).is_none());
        viewer.slideshow = None;
        viewer.loop_browsing = false;
        viewer.navigate(true);
        assert_eq!(viewer.boundary_hint, Some("Last image"));
        assert_eq!(viewer.file.as_ref(), Some(&last));
        viewer.navigate(false);
        viewer.navigate(false);
        assert_eq!(viewer.boundary_hint, Some("First image"));
        assert_eq!(viewer.file.as_ref(), Some(&first));
        viewer.loop_browsing = true;
        viewer.entries.retain(|entry| entry.path != last);
        assert!(viewer.neighbor(true).is_none() && viewer.neighbor(false).is_none());
    }

    #[test]
    fn folder_header_fits_narrow_and_wide_sidebars_in_both_themes() {
        let root = tempfile::tempdir().unwrap();
        let folder = root
            .path()
            .join("A very long album name that should leave room for the star");
        std::fs::create_dir_all(folder.join("Scans")).unwrap();
        std::fs::write(folder.join("frame.png"), []).unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut viewer = Viewer::new(&creation, OpenQueue::default());
        viewer.folder = Some(folder.clone());
        viewer.entries = work::folder(&folder).unwrap();
        crate::theme::apply(&ctx, Layout::StudioDesk);
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            ctx.set_theme(theme);
            for (width, summary) in [(142., "1 image"), (310., "1 image  ·  1 folder")] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 310.),
                    )),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let limit = width;
                            viewer.folder_header(ui, false);
                            viewer.folder_navigation(ui);
                            viewer.folder_actions(ui);
                            assert!(
                                ui.min_rect().right() <= limit + 1.,
                                "{:?} vs {limit}",
                                ui.min_rect()
                            );
                        });
                });
                assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.job.text == summary)));
            }
        }
    }

    #[test]
    fn browsing_keeps_the_floating_list_dock_and_canvas_steady() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..24 {
            RgbaImage::new(40, 20)
                .save(dir.path().join(format!("image {index:02}.png")))
                .unwrap();
        }
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        v.layout = Layout::FloatingControls;
        v.browser = true;
        v.info.visible = true;
        v.browse_transition = TransitionStyle::Instant;
        let wait = |v: &mut Viewer| {
            let start = Instant::now();
            while v.loading || v.entries.len() != 24 || v.info.loaded.is_none() {
                v.receive(&ctx);
                assert!(
                    !v.error && start.elapsed() < Duration::from_secs(5),
                    "{}",
                    v.status
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let frame = |v: &mut Viewer| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(920., 680.),
                    )),
                    ..Default::default()
                },
                |ctx| v.workspace(ctx),
            )
        };
        let positions = |out: &egui::FullOutput| {
            let row = out
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == "image 11.png" => {
                        Some(text.pos)
                    }
                    _ => None,
                })
                .expect("neighbour is visible");
            let bounds = |id| ctx.read_response(egui::Id::new(id)).unwrap().rect;
            (
                row,
                bounds("focus-folder"),
                bounds("floating-controls"),
                bounds("floating-image-info"),
            )
        };
        v.open_file(dir.path().join("image 12.png"));
        wait(&mut v);
        for _ in 0..3 {
            frame(&mut v);
        }
        let before = positions(&frame(&mut v));
        let outgoing = v.picture.as_ref().unwrap().1.id();
        v.navigate(false);
        assert!(v.loading && !v.can_transform_image());
        let pending = frame(&mut v);
        assert_eq!(positions(&pending), before);
        assert_eq!(positions(&frame(&mut v)), before);
        assert!(pending.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Mesh(mesh) if mesh.texture_id == outgoing)
        }));
        wait(&mut v);
        assert_eq!(v.current_index(), Some(11));
        assert!(v.transition.is_none() && v.browse.loading_since.is_none());
        assert_eq!(positions(&frame(&mut v)), before);

        // Repeated navigation must hold the last real image and honor the
        // selected transition only once the most recent request completes.
        v.browse_transition = TransitionStyle::Fade;
        v.navigate(true);
        v.navigate(true);
        assert!(v.transition.as_ref().unwrap().started.is_none());
        wait(&mut v);
        assert_eq!(v.current_index(), Some(13));
        assert!(v.transition.as_ref().unwrap().started.is_some());
    }

    #[test]
    fn floating_folder_moves_resizes_and_scrolls_through_rows() {
        let folder = tempfile::tempdir().unwrap();
        for index in 0..24 {
            std::fs::write(folder.path().join(format!("image {index:02}.png")), []).unwrap();
        }
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut viewer = Viewer::new(&creation, OpenQueue::default());
        viewer.layout = Layout::FloatingControls;
        viewer.browser = true;
        viewer.folder = Some(folder.path().to_owned());
        viewer.entries = work::folder(folder.path()).unwrap();
        for entry in &viewer.entries {
            viewer
                .thumbnails
                .insert(entry.path.clone(), 110, Err(Unavailable::Failed));
        }
        let stage = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(680., 420.));
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(stage),
                    events,
                    ..Default::default()
                },
                |ctx| viewer.floating_folder(ctx, stage),
            )
        };
        let shows = |output: &egui::FullOutput, label: &str| {
            output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.job.text == label)
            })
        };

        frame(vec![]);
        let output = frame(vec![]);
        assert!(shows(&output, "24 images"));
        assert!(shows(&output, "image 00.png"));
        assert!(!shows(&output, "image 20.png"));
        let bounds = || {
            ctx.read_response(egui::Id::new("focus-folder"))
                .unwrap()
                .rect
        };
        let panel = bounds();
        assert!(stage.contains_rect(panel));
        assert!(panel.width() >= 300. && panel.height() >= 290., "{panel:?}");
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let title = panel.left_top() + egui::vec2(110., 28.);
        let offset = egui::vec2(115., 40.);
        let hover = frame(vec![egui::Event::PointerMoved(title)]);
        assert_eq!(hover.platform_output.cursor_icon, egui::CursorIcon::Grab);
        frame(vec![button(title, true)]);
        let drag = frame(vec![egui::Event::PointerMoved(title + offset)]);
        assert_eq!(drag.platform_output.cursor_icon, egui::CursorIcon::Grabbing);
        frame(vec![button(title + offset, false)]);
        frame(vec![]);
        let moved = bounds();
        assert_eq!(moved, panel.translate(offset));

        let corner = moved.right_bottom() - egui::vec2(2., 2.);
        let resized = corner + egui::vec2(70., -45.);
        frame(vec![egui::Event::PointerMoved(corner)]);
        frame(vec![button(corner, true)]);
        frame(vec![egui::Event::PointerMoved(resized)]);
        frame(vec![button(resized, false)]);
        frame(vec![]);
        let after = bounds();
        assert_eq!(after.left_top(), moved.left_top());
        assert!(
            after.width() > panel.width() + 50. && after.height() < panel.height() - 30.,
            "corner drag should resize both axes: {panel:?} to {after:?}"
        );
        assert!(stage.contains_rect(after));

        // The panel center can be in the path bar after shrinking it.
        // Exercise scrolling over the actual first row instead.
        let first_row = frame(vec![])
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "image 00.png" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("first file is visible after resizing");
        frame(vec![egui::Event::PointerMoved(first_row)]);
        frame(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -400.),
            modifiers: egui::Modifiers::NONE,
        }]);
        for _ in 0..12 {
            frame(vec![]);
        }
        let output = frame(vec![]);
        assert!(!shows(&output, "image 00.png"));
        assert!(shows(&output, "image 10.png"));
        assert_eq!(bounds(), after);

        let grip = after.left_top() + egui::vec2(17., 28.);
        let edge = stage.right_bottom() - egui::vec2(1., 1.);
        frame(vec![egui::Event::PointerMoved(grip)]);
        frame(vec![button(grip, true)]);
        frame(vec![egui::Event::PointerMoved(edge)]);
        frame(vec![button(edge, false)]);
        frame(vec![]);
        // Window positions snap to pixels, while the resized height can be fractional.
        let clamped = bounds();
        assert!(stage.contains_rect(clamped));
        assert!(
            clamped
                .right_bottom()
                .distance(stage.shrink(10.).right_bottom())
                < 1.
        );

        let close = clamped.right_top() + egui::vec2(-25., 28.);
        let star = close - egui::vec2(36., 0.);
        for pos in [star, close] {
            let hover = frame(vec![egui::Event::PointerMoved(pos)]);
            assert_eq!(
                hover.platform_output.cursor_icon,
                egui::CursorIcon::PointingHand
            );
        }
        frame(vec![button(close, true)]);
        frame(vec![button(close, false)]);
        assert!(!viewer.browser);
    }

    fn label(output: &egui::FullOutput, text: &str) -> Option<egui::Pos2> {
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos + t.galley.size() / 2.),
            _ => None,
        })
    }

    // Locate the three equal strokes in the rendered toolbar, including floating areas.
    fn hamburger(output: &egui::FullOutput) -> egui::Pos2 {
        let bars: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points: [a, b], .. }
                    if a.y == b.y && (b.x - a.x - 18.).abs() < 0.1 =>
                {
                    Some(a.lerp(*b, 0.5))
                }
                _ => None,
            })
            .collect();
        assert_eq!(bars.len(), 3, "expected one More Tools button");
        assert!(bars[0].x == bars[1].x && bars[1].x == bars[2].x);
        assert!(bars[0].y < bars[1].y && bars[1].y < bars[2].y);
        bars[1]
    }

    #[test]
    fn logo_is_passive_and_more_tools_opens_inward_at_the_right_edge() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut viewer = Viewer::new(&creation, OpenQueue::default());
        viewer.layout = Layout::StudioDesk;
        viewer.browser = false;
        let texture = viewer.app_icon.id();
        let popup_id = egui::Id::new("seyir-options");
        for (width, height) in [(680., 420.), (800., 540.), (1366., 768.)] {
            let stage = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
            let mut frame = |events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(stage),
                        events,
                        ..Default::default()
                    },
                    |ctx| viewer.workspace(ctx),
                )
            };
            let click = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![]);
            let output = frame(vec![]);
            let logo = output
                .shapes
                .iter()
                .find(|s| {
                    s.shape.texture_id() == texture && s.shape.visual_bounding_rect().width() < 34.
                })
                .expect("Seyir logo")
                .shape
                .visual_bounding_rect()
                .center();
            let menu = hamburger(&output);
            assert!(logo.x < 34. && menu.x > width - 34. && (logo.y - menu.y).abs() <= 1.);
            for point in [logo, menu] {
                frame(vec![egui::Event::PointerMoved(point), click(point, true)]);
                frame(vec![click(point, false)]);
                assert_eq!(egui::Popup::is_id_open(&ctx, popup_id), point == menu);
            }
            frame(vec![]);
            let output = frame(vec![]);
            let popup = ctx.read_response(popup_id).unwrap().rect;
            assert!(stage.contains_rect(popup) && popup.top() > menu.y + 16.);
            assert!((popup.right() - menu.x - 16.5).abs() < 1.);
            let file = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == "File" => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap();
            frame(vec![egui::Event::PointerMoved(file)]);
            frame(vec![]);
            let output = frame(vec![]);
            assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.job.text == "Open" && t.pos.x < popup.left() && stage.contains(t.pos))));
            egui::Popup::close_all(&ctx);
        }
    }

    #[test]
    fn floating_more_opens_settings_on_an_empty_canvas_at_minimum_size() {
        for os in [
            egui::os::OperatingSystem::Windows,
            egui::os::OperatingSystem::Mac,
        ] {
            check_floating_more(os);
        }
    }

    fn check_floating_more(os: egui::os::OperatingSystem) {
        let ctx = egui::Context::default();
        ctx.set_os(os);
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut viewer = Viewer::new(&creation, OpenQueue::default());
        viewer.info.visible = false;
        let directory = tempfile::tempdir().unwrap();
        let recent_path = directory.path().join("Recent test image.png");
        RgbaImage::new(2, 2).save(&recent_path).unwrap();
        viewer.recents = recents::Recents::default();
        for i in 0..11 {
            let other = directory.path().join(format!("Other {i}.png"));
            std::fs::copy(&recent_path, &other).unwrap();
            viewer.recents.record(&other).unwrap();
        }
        viewer.recents.record(&recent_path).unwrap();
        let stage = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(680., 420.));
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(stage),
                    events,
                    ..Default::default()
                },
                |ctx| viewer.floating_controls(ctx, stage),
            )
        };
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };

        frame(vec![]);
        let output = frame(vec![]);
        assert!(
            label(&output, "More").is_none(),
            "the dock uses icons alone"
        );
        let more = hamburger(&output);
        let dock = ctx
            .read_response(egui::Id::new("floating-controls"))
            .unwrap();
        assert!(dock.rect.right() - more.x < 27.);
        frame(vec![egui::Event::PointerMoved(more), click(more, true)]);
        frame(vec![click(more, false)]);
        frame(vec![]);
        let output = frame(vec![]);
        let parent_id = egui::Id::new("seyir-options");
        let popup = ctx.read_response(parent_id).expect("More Tools is open");
        assert!(stage.contains_rect(popup.rect));
        assert!(popup.rect.bottom() < more.y - 16.);
        assert!((popup.rect.right() - more.x - 16.5).abs() <= 1.);
        assert!(popup.rect.width() < 220. && popup.rect.height() > popup.rect.width());
        for command in [
            "File",
            "View",
            "Edit",
            "Collage",
            "Manage Images",
            "Picks",
            "Undo",
            "Redo",
            "Show Image Properties",
            "Settings…",
        ] {
            let at = label(&output, command).unwrap_or_else(|| panic!("missing {command}"));
            assert!(popup.rect.contains(at));
        }

        for name in ["Copy for Sharing", "Copy Image", "Copy Resized…"] {
            assert!(label(&output, name).is_none());
        }

        let file = label(&output, "File").unwrap();
        frame(vec![egui::Event::PointerMoved(file)]);
        frame(vec![]);
        let output = frame(vec![]);
        for name in [
            "Rename…",
            "Copy File to Folder…",
            "Move to…",
            "Duplicate",
            "Move to Trash",
        ] {
            assert!(
                label(&output, name).is_none(),
                "{name} belongs in Manage Images"
            );
        }
        for (command, modifiers, key) in [
            ("Save Image", egui::Modifiers::COMMAND, egui::Key::S),
            (
                "Save As…",
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::S,
            ),
            ("Print…", egui::Modifiers::COMMAND, egui::Key::P),
        ] {
            let shortcut = ctx
                .format_shortcut(&egui::KeyboardShortcut::new(modifiers, key))
                .replace("Cmd+", "⌘");
            let hint = label(&output, &shortcut).expect("File shortcut badge");
            let name = label(&output, command).unwrap();
            assert!(hint.x > name.x && (hint.y - name.y).abs() <= 1.);
        }
        let open = label(&output, "Open").expect("File contains Open");
        assert!(stage.contains(open));
        for name in [
            "Folder tools",
            "Find in This Folder…",
            "Paste image",
            "From Clipboard",
            "Saved Edit",
            "Image…",
            "Folder…",
            "ZIP…",
            "Collage Project…",
            "Edit Project",
            "Recent Images",
        ] {
            assert!(
                label(&output, name).is_none(),
                "{name} must not be in the File menu"
            );
        }
        let picks = label(&output, "Picks").unwrap();
        let collage = label(&output, "Collage").unwrap();
        frame(vec![egui::Event::PointerMoved(picks)]);
        // Wider Windows shortcut badges put File on the left. egui keeps it
        // open until pointer motion toward that submenu has settled.
        let output = (0..8)
            .map(|_| frame(vec![]))
            .find(|out| label(out, "Copy Picks to…").is_some())
            .unwrap_or_else(|| panic!("Picks did not open on {os:?}"));
        assert!(label(&output, collage::CREATE).is_none());
        frame(vec![egui::Event::PointerMoved(collage)]);
        frame(vec![]);
        let output = frame(vec![]);
        let create = label(&output, collage::CREATE).expect("Collage offers Create");
        let project = label(&output, collage::OPEN_PROJECT).expect("Collage offers Open");
        assert!(stage.contains(create) && stage.contains(project) && create.y < project.y);
        frame(vec![egui::Event::PointerMoved(file)]);
        frame(vec![]);
        frame(vec![]);
        frame(vec![egui::Event::PointerMoved(open)]);
        frame(vec![]);
        let output = frame(vec![]);
        let mut last = 0.;
        for name in [
            "Image…",
            "Folder…",
            "ZIP…",
            "Collage Project…",
            "Edit Project",
            "From Clipboard",
            "Recent Images",
        ] {
            let at = label(&output, name).unwrap_or_else(|| panic!("missing Open → {name}"));
            assert!(stage.contains(at) && at.y > last, "{name} at {at:?}");
            last = at.y;
        }
        for (name, key) in [("Image…", egui::Key::O), ("From Clipboard", egui::Key::V)] {
            let hint = ctx
                .format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, key))
                .replace("Cmd+", "⌘");
            let badge = label(&output, &hint).expect("Open menu shortcut");
            let command = label(&output, name).unwrap();
            assert!(badge.x > command.x && (badge.y - command.y).abs() <= 1.);
        }
        let recent_images = label(&output, "Recent Images").unwrap();
        frame(vec![egui::Event::PointerMoved(recent_images)]);
        let output = frame(vec![]);
        assert!(stage.contains(label(&output, "Clear Recent Images").unwrap()));
        let recent_image =
            label(&output, "Recent test image.png").expect("Recent Images opens a submenu");
        let output = frame(vec![egui::Event::PointerMoved(recent_image)]);
        assert!(label(&output, "Recent test image.png").is_some());
        frame(vec![click(recent_image, true)]);
        frame(vec![click(recent_image, false)]);

        assert!(!egui::Popup::is_any_open(&ctx));
        // Loading the first photo removes the Open Image tile and recenters the dock.
        frame(vec![]);
        let more = hamburger(&frame(vec![]));
        frame(vec![egui::Event::PointerMoved(more), click(more, true)]);
        frame(vec![click(more, false)]);
        frame(vec![]);
        let output = frame(vec![]);
        let settings = label(&output, "Settings…").expect("Settings is in the More Tools menu");
        frame(vec![egui::Event::PointerMoved(settings)]);
        frame(vec![
            egui::Event::PointerMoved(settings),
            click(settings, true),
        ]);
        frame(vec![click(settings, false)]);
        assert!(viewer.settings_open);
        assert_eq!(viewer.file.as_deref(), Some(recent_path.as_path()));
    }

    #[test]
    fn hamburger_keeps_management_and_image_menu_only_offers_applicable_actions() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut viewer = Viewer::new(&creation, OpenQueue::default());
        let pixels = RgbaImage::new(640, 480);
        let texture = load_texture(&ctx, "test photo", &pixels);
        viewer.picture = Some((
            Arc::new(Decoded {
                pixels,
                format: "PNG".into(),
            }),
            texture,
        ));
        viewer.original = viewer.picture.as_ref().map(|(image, _)| image.clone());
        viewer.bediz = Some(true);
        viewer.browser = false;
        let stage = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024., 760.));
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let frame = |viewer: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(stage),
                    events,
                    ..Default::default()
                },
                |ctx| viewer.workspace(ctx),
            )
        };
        let check_menu = |output: &egui::FullOutput| {
            for old in ["Edit Image", "Adjust Image…", "Resize Image…"] {
                assert!(label(output, old).is_none(), "old menu label {old}");
            }
            let names = [
                "Adjust…",
                "Full Image · Selected Area",
                "Light & Color…",
                "Crop…",
                "Resize…",
                "Perspective…",
                "Flip Horizontal",
                "Flip Vertical",
                "90° left",
                "0.0°",
                "Edit History",
                "Edit in Bediz",
            ];
            let positions = names.map(|name| {
                label(output, name)
                    .unwrap_or_else(|| panic!("missing {name}"))
                    .y
            });
            assert!(positions.windows(2).all(|p| p[0] < p[1]));
            assert!(label(output, "Fine angle").is_none());
            let value = label(output, "0.0°").unwrap();
            assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(rail)
                    if rail.rect.width() > 80. && rail.rect.height() < 12.
                        && rail.rect.right() < value.x && (rail.rect.center().y - value.y).abs() <= 2.
            )), "angle value should sit beside the slider");

            let left = label(output, "90° left").unwrap();
            let right = label(output, "90° right").unwrap();
            assert!(left.x < right.x && (left.y - right.y).abs() <= 1.);
        };
        for layout in [
            Layout::StudioDesk,
            Layout::Filmstrip,
            Layout::ContactSheet,
            Layout::FocusMode,
            Layout::ToolRail,
        ] {
            viewer.layout = layout;
            frame(&mut viewer, vec![]);
            let output = frame(&mut viewer, vec![]);
            assert!(label(&output, "Edit").is_none());
            let rotate = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Path(arc) if arc.points.len() == 33 && !arc.closed => {
                        Some(arc.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .expect("one-click Rotate button");
            frame(
                &mut viewer,
                vec![
                    egui::Event::PointerMoved(rotate),
                    button(rotate, egui::PointerButton::Primary, true),
                ],
            );
            frame(
                &mut viewer,
                vec![button(rotate, egui::PointerButton::Primary, false)],
            );
            assert_eq!(viewer.canvas.angle, 90., "Rotate in {layout:?}");
            viewer.step_edit_history(false);
            assert_eq!(viewer.canvas.angle, 0.);
            let more = hamburger(&output);
            if matches!(
                layout,
                Layout::StudioDesk | Layout::Filmstrip | Layout::ContactSheet
            ) {
                assert!(stage.right() - more.x < 32. && (more.y - rotate.y).abs() <= 1.);
            }
            frame(
                &mut viewer,
                vec![
                    egui::Event::PointerMoved(more),
                    button(more, egui::PointerButton::Primary, true),
                ],
            );
            frame(
                &mut viewer,
                vec![button(more, egui::PointerButton::Primary, false)],
            );
            let output = frame(&mut viewer, vec![]);
            assert!(label(&output, "File").is_some(), "More Tools in {layout:?}");
            for name in ["Copy for Sharing", "Copy Image", "Copy Resized…"] {
                assert!(label(&output, name).is_none());
            }
            assert!(label(&output, "Picks").is_some());
            let [edit, collage, manage] =
                ["Edit", "Collage", "Manage Images"].map(|name| label(&output, name).unwrap());
            assert!(edit.y < collage.y && collage.y < manage.y);
            for (item, commands) in [
                (
                    manage,
                    &[
                        "Rename…",
                        "Copy File to Folder…",
                        "Move to…",
                        "Duplicate",
                        "Move to Trash",
                        "Copy Image",
                        "Copy Resized…",
                        "Copy for Sharing",
                    ][..],
                ),
                (
                    collage,
                    &[
                        collage::CREATE,
                        collage::OPEN_PROJECT,
                        "Create from Picks…",
                        "Create from Selection…",
                        collage::WALL,
                        "Recent Projects",
                    ][..],
                ),
                (edit, &["Adjust…", "Light & Color…", "Crop…", "Resize…"][..]),
            ] {
                frame(&mut viewer, vec![egui::Event::PointerMoved(item)]);
                // Moving back up the menu closes the previous popup before sizing its sibling.
                for _ in 0..5 {
                    frame(&mut viewer, vec![]);
                }
                let sub = frame(&mut viewer, vec![]);
                if item == edit {
                    check_menu(&sub);
                }
                for name in commands {
                    let at =
                        label(&sub, name).unwrap_or_else(|| panic!("{layout:?} missing {name}"));
                    assert!(stage.contains(at), "{name} at {at:?}");
                }
            }
            egui::Popup::close_all(&ctx);
        }

        viewer.layout = Layout::StudioDesk;
        frame(&mut viewer, vec![]);
        let pos = stage.center();
        frame(
            &mut viewer,
            vec![
                egui::Event::PointerMoved(pos),
                button(pos, egui::PointerButton::Secondary, true),
            ],
        );
        frame(
            &mut viewer,
            vec![button(pos, egui::PointerButton::Secondary, false)],
        );
        let output = frame(&mut viewer, vec![]);
        // A pasted photo has no file, folder neighbours or Pick state.
        for removed in [
            "File",
            "Manage Images",
            "Collage",
            "Picks",
            "Pick",
            "Unpick",
            "Show Image Properties",
            "Compare Side by Side",
            "Undo",
            "Rotate right 90°",
            "Edit in Bediz",
            "Transition",
            "Rename…",
            "Copy Resized…",
            "Copy for Sharing",
            "Move to Trash",
            collage::CREATE,
            collage::OPEN_PROJECT,
        ] {
            assert!(label(&output, removed).is_none(), "{removed}");
        }
        for name in ["Copy Image", "Edit", "Add to Collage", "View", "Redo"] {
            assert!(
                stage.contains(label(&output, name).unwrap_or_else(|| panic!("missing {name}")))
            );
        }
        let view = label(&output, "View").unwrap();
        frame(&mut viewer, vec![egui::Event::PointerMoved(view)]);
        frame(&mut viewer, vec![]);
        let viewed = frame(&mut viewer, vec![]);
        for name in ["Zoom In", "Fit Image", "Color Picker"] {
            assert!(label(&viewed, name).is_some(), "{name}");
        }
        for name in [
            "Quick Grid",
            "Smart Review",
            "Always on Top",
            "Info Overlay",
            "Split comparison",
        ] {
            assert!(label(&viewed, name).is_none(), "{name}");
        }
        let edit = label(&output, "Edit").unwrap();
        assert!(edit.y < label(&output, "Add to Collage").unwrap().y);
        frame(&mut viewer, vec![egui::Event::PointerMoved(edit)]);
        frame(&mut viewer, vec![]);
        frame(
            &mut viewer,
            vec![button(edit, egui::PointerButton::Primary, true)],
        );
        frame(
            &mut viewer,
            vec![button(edit, egui::PointerButton::Primary, false)],
        );
        let editing = frame(&mut viewer, vec![]);
        check_menu(&editing);
        assert!(label(&editing, "Revert to Original").is_none());
        assert!(label(&editing, "Reset rotation").is_none());

        // This entry must work without entering Manage Images. The headless
        // viewer only queues the rendered pixels, leaving the OS clipboard alone.
        let copy = label(&output, "Copy Image").unwrap();
        frame(&mut viewer, vec![egui::Event::PointerMoved(copy)]);
        frame(
            &mut viewer,
            vec![button(copy, egui::PointerButton::Primary, true)],
        );
        frame(
            &mut viewer,
            vec![button(copy, egui::PointerButton::Primary, false)],
        );
        assert!(viewer.copying);
    }

    #[test]
    fn both_edit_menus_open_adjust_from_either_line_and_keep_the_color_shortcut() {
        use crate::crop::command_position;
        use egui::{Event, PointerButton, Pos2, Rect, vec2};

        for from_image in [true, false] {
            for command in ["Adjust…", "Full Image · Selected Area", "Light & Color…"] {
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                let mut v = Viewer::new(
                    &eframe::CreationContext::_new_kittest(ctx.clone()),
                    OpenQueue::default(),
                );
                v.layout = Layout::StudioDesk;
                v.browser = false;
                let photo = Arc::new(Decoded {
                    pixels: RgbaImage::new(240, 160),
                    format: "PNG".into(),
                });
                v.picture = Some((photo.clone(), load_texture(&ctx, "test", &photo.pixels)));
                v.original = Some(photo.clone());
                let stage = Rect::from_min_size(Pos2::ZERO, vec2(1024., 760.));
                let mut frame = |events| {
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(stage),
                            events,
                            ..Default::default()
                        },
                        |ctx| v.workspace(ctx),
                    )
                };
                let click = |pos, button, pressed| Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                frame(vec![]);
                let base = frame(vec![]);
                let (origin, button) = if from_image {
                    (stage.center(), PointerButton::Secondary)
                } else {
                    (hamburger(&base), PointerButton::Primary)
                };
                frame(vec![
                    Event::PointerMoved(origin),
                    click(origin, button, true),
                ]);
                frame(vec![click(origin, button, false)]);
                frame(vec![]);
                let edit = command_position(&frame(vec![]), "Edit").unwrap();
                frame(vec![Event::PointerMoved(edit)]);
                frame(vec![]);
                let submenu = frame(vec![]);
                let at = label(&submenu, command).expect("visible command");
                assert!(command_position(&submenu, "Adjust…").is_some());
                assert!(command_position(&submenu, "Full Image · Selected Area").is_none());
                frame(vec![
                    Event::PointerMoved(at),
                    click(at, PointerButton::Primary, true),
                ]);
                frame(vec![click(at, PointerButton::Primary, false)]);
                assert!(!egui::Popup::is_any_open(&ctx));
                assert!(
                    v.region_editor_open(),
                    "{command} via image menu: {from_image}"
                );
                assert!(v.crop.as_ref().unwrap().selection.full_image());
                assert_eq!(v.color_session().is_some(), command == "Light & Color…");
                assert!(Arc::ptr_eq(&photo, &v.picture.as_ref().unwrap().0));
            }
        }
    }

    #[test]
    fn image_group_labels_fit_short_windows_in_both_themes_and_all_languages() {
        use crate::i18n::Language;
        use egui::{Event, Pos2, Rect, vec2};
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        let stage = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        v.layout = Layout::StudioDesk;
        v.browser = false;
        v.info.visible = false;
        let pixels = RgbaImage::new(8, 8);
        let texture = load_texture(&ctx, "test", &pixels);
        v.picture = Some((
            Arc::new(Decoded {
                pixels,
                format: "PNG".into(),
            }),
            texture,
        ));
        // Exercise the tallest menu with saved adjustments and edits to copy and paste.
        v.edit_history.recipe = Arc::new(vec![image_edit::Operation::Flip(true)]);
        v.copied_edits = v.edit_history.recipe.clone();
        v.file = Some("sample.png".into());
        v.original = v.picture.as_ref().map(|(image, _)| image.clone());
        v.start_region_effect(&ctx, region_effect::Mode::Select);
        v.edit_history.editable = Some((
            Arc::downgrade(&v.picture.as_ref().unwrap().0),
            Box::new(v.crop.take().unwrap()),
        ));
        v.editing_image = false;
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(stage),
                    events,
                    ..Default::default()
                },
                |ctx| v.workspace(ctx),
            )
        };
        let click = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for &lang in Language::ALL {
            lang.activate();
            // Use the same script-specific fonts as the language picker, not placeholder glyphs.
            crate::theme::install_ui_font(&ctx, false);
            for dark in [false, true] {
                ctx.set_visuals(if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
                let label = |out: &egui::FullOutput, key: &str| {
                    let (rect, clip) = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == tr(key) => {
                                Some((Rect::from_min_size(t.pos, t.galley.size()), s.clip_rect))
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("{lang:?} {key} missing"));
                    assert!(
                        stage.intersect(clip).expand(2.).contains_rect(rect),
                        "{lang:?} {key} at {rect:?} clipped to {clip:?}"
                    );
                    rect.center()
                };
                frame(&mut v, vec![]);
                let at = hamburger(&frame(&mut v, vec![]));
                frame(&mut v, vec![Event::PointerMoved(at), click(at, true)]);
                frame(&mut v, vec![click(at, false)]);
                for _ in 0..3 {
                    frame(&mut v, vec![]);
                }
                let main = frame(&mut v, vec![]);
                label(&main, "Settings…");
                let parent = ctx.read_response("seyir-options".into()).unwrap().rect;
                assert!(
                    stage.expand(1.).contains_rect(parent),
                    "{lang:?} {parent:?}"
                );
                for (key, first, last) in [
                    ("View", "Fit Image", "Always on Top"),
                    ("Edit", "Adjust…", "Saved Edit"),
                    ("Collage", "Create from Picks…", "Recent Projects"),
                    ("Manage Images", "Copy Image", "Move to Trash"),
                ] {
                    let pos = label(&main, key);
                    frame(&mut v, vec![Event::PointerMoved(pos)]);
                    for _ in 0..5 {
                        frame(&mut v, vec![]);
                    }
                    let out = frame(&mut v, vec![]);
                    if key == "Edit" {
                        let (full, area) = (tr("Full Image"), tr("Selected Area"));
                        let hint = if lang.rtl() {
                            format!("{area} · {full}")
                        } else {
                            format!("{full} · {area}")
                        };
                        let target = label(&out, &hint);
                        assert!(label(&out, first).y < target.y);
                        assert!(target.y < label(&out, "Light & Color…").y);
                        for name in [
                            "Resize…",
                            "Re-edit Adjustments…",
                            "Copy edits",
                            "Paste edits",
                        ] {
                            label(&out, name);
                        }
                    }
                    for command in [first, last] {
                        let center = label(&out, command);
                        assert!(
                            center.x < parent.left(),
                            "{lang:?} {command} opens across {parent:?} at {center:?}"
                        );
                    }
                }
                egui::Popup::close_all(&ctx);
            }
        }
        Language::English.activate();
    }

    #[test]
    fn image_menu_opens_from_keyboard_or_one_stationary_finger() {
        use crate::canvas::touch_events::{primary_touch, touch};
        use egui::{Event, Key, Modifiers, TouchPhase};
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut viewer = Viewer::new(&creation, OpenQueue::default());
        let pixels = RgbaImage::new(480, 240);
        let texture = load_texture(&ctx, "test photo", &pixels);
        viewer.picture = Some((
            Arc::new(Decoded {
                pixels,
                format: "PNG".into(),
            }),
            texture,
        ));
        let stage = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024., 760.));
        let frame = |v: &mut Viewer, time, events| {
            let mut input = egui::RawInput {
                screen_rect: Some(stage),
                time: Some(time),
                events,
                ..Default::default()
            };
            v.touch_input.prepare(&ctx, &mut input);
            ctx.run(input, |ctx| {
                crate::theme::input_style(ctx, false);
                v.shortcuts(ctx);
                egui::CentralPanel::default().show(ctx, |ui| v.image_stage(ui, false));
            })
        };
        let key = |key, modifiers| {
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    modifiers,
                    pressed,
                    physical_key: None,
                    repeat: false,
                })
                .to_vec()
        };
        let has = |output: &egui::FullOutput, name: &str| label(output, name).is_some();
        // Only the canvas participates in the stage's tab order.
        frame(&mut viewer, 0., vec![]);
        frame(&mut viewer, 0.1, key(Key::F10, Modifiers::SHIFT));
        assert!(!egui::Popup::is_any_open(&ctx));
        frame(&mut viewer, 0.2, key(Key::Tab, Modifiers::NONE));
        frame(&mut viewer, 0.3, key(Key::F10, Modifiers::SHIFT));
        let menu = frame(&mut viewer, 0.4, vec![]);
        assert!(has(&menu, "Edit"));
        frame(&mut viewer, 0.41, key(Key::Escape, Modifiers::NONE));
        assert!(!egui::Popup::is_any_open(&ctx));
        frame(&mut viewer, 0.42, key(Key::F10, Modifiers::SHIFT));
        assert!(egui::Popup::is_any_open(&ctx));
        frame(&mut viewer, 0.5, key(Key::ArrowRight, Modifiers::NONE));
        let edit = frame(&mut viewer, 0.6, vec![]);
        assert!(has(&edit, "Adjust…"));
        assert!(has(&edit, "Full Image · Selected Area"));
        assert!(has(&edit, "Crop…"));
        assert!(has(&edit, "Resize…"));
        frame(&mut viewer, 0.7, key(Key::Enter, Modifiers::NONE));
        assert!(viewer.region_editor_open());
        assert!(viewer.color_session().is_none());
        viewer.crop = None;
        assert!(!egui::Popup::is_any_open(&ctx));
        viewer.editing_image = false;

        let point = stage.center();
        let other = point + egui::vec2(60., 0.);
        frame(&mut viewer, 1., primary_touch(TouchPhase::Start, point));
        frame(&mut viewer, 1.1, vec![touch(2, TouchPhase::Start, other)]);
        frame(&mut viewer, 2., vec![]);
        assert!(
            !egui::Popup::is_any_open(&ctx),
            "a two-finger hold is a pinch"
        );
        frame(&mut viewer, 2.1, vec![touch(2, TouchPhase::End, other)]);
        frame(&mut viewer, 2.2, primary_touch(TouchPhase::End, point));
        let margin = egui::pos2(point.x, 15.);
        frame(&mut viewer, 3., primary_touch(TouchPhase::Start, margin));
        frame(&mut viewer, 4., vec![]);
        assert!(
            !egui::Popup::is_any_open(&ctx),
            "hold must start on the photo"
        );
        frame(&mut viewer, 4.1, primary_touch(TouchPhase::End, margin));
        frame(&mut viewer, 5., primary_touch(TouchPhase::Start, point));
        frame(&mut viewer, 5.1, primary_touch(TouchPhase::Move, other));
        frame(&mut viewer, 5.2, primary_touch(TouchPhase::Move, point));
        frame(&mut viewer, 6., vec![]);
        assert!(
            !egui::Popup::is_any_open(&ctx),
            "moving a finger cancels the hold"
        );
        frame(&mut viewer, 6.1, primary_touch(TouchPhase::End, point));
        frame(&mut viewer, 7., primary_touch(TouchPhase::Start, point));
        frame(&mut viewer, 7.1, vec![]);
        assert!(!egui::Popup::is_any_open(&ctx));
        frame(&mut viewer, 8., vec![]);
        assert!(egui::Popup::is_any_open(&ctx));
        frame(&mut viewer, 8.1, primary_touch(TouchPhase::End, point));
        let held = frame(&mut viewer, 8.2, vec![]);
        assert!(has(&held, "Edit") && has(&held, "Copy Image"));
        assert!(viewer.crop.is_none());
        frame(&mut viewer, 8.3, key(Key::Escape, Modifiers::NONE));

        // Some touch devices don't send a matching pointer press. A little
        // movement still counts as a hold and the menu uses the contact point.
        let start = point - egui::vec2(110., 65.);
        frame(&mut viewer, 9., vec![touch(4, TouchPhase::Start, start)]);
        let jitter = start + egui::vec2(8., 2.);
        frame(&mut viewer, 9.4, vec![touch(4, TouchPhase::Move, jitter)]);
        assert!(!egui::Popup::is_any_open(&ctx));
        frame(&mut viewer, 9.6, vec![]);
        assert_eq!(viewer.image_menu_anchor, Some(start));
        frame(&mut viewer, 9.65, vec![touch(4, TouchPhase::End, jitter)]);
        let held = frame(&mut viewer, 9.7, vec![]);
        assert!(has(&held, "Edit") && has(&held, "Copy Image"));
        frame(&mut viewer, 9.8, key(Key::Escape, Modifiers::NONE));
        assert!(!egui::Popup::is_any_open(&ctx));
        frame(&mut viewer, 9.9, vec![]);

        // Finger-up before egui's own long-click deadline can emit a normal
        // click. The menu must survive that click and accept the next tap.
        frame(&mut viewer, 10., primary_touch(TouchPhase::Start, point));
        frame(&mut viewer, 10.6, vec![]);
        assert!(viewer.canvas.holding_menu(), "missing hold");
        assert!(egui::Popup::is_any_open(&ctx), "missing menu");
        frame(&mut viewer, 10.65, primary_touch(TouchPhase::End, point));
        assert!(egui::Popup::is_any_open(&ctx), "closed on release");
        let held = frame(&mut viewer, 10.7, vec![]);
        let edit = label(&held, "Edit").expect("menu remains open after lift");
        frame(&mut viewer, 10.75, primary_touch(TouchPhase::Start, edit));
        frame(&mut viewer, 10.8, primary_touch(TouchPhase::End, edit));
        let opened = frame(&mut viewer, 10.9, vec![]);
        assert!(has(&opened, "Adjust…"));
        let hint = label(&opened, "Full Image · Selected Area").unwrap();
        frame(&mut viewer, 11., primary_touch(TouchPhase::Start, hint));
        frame(&mut viewer, 11.1, primary_touch(TouchPhase::End, hint));
        assert!(viewer.region_editor_open());
        assert!(!egui::Popup::is_any_open(&ctx));
    }

    #[test]
    fn more_tools_undoes_rotation_from_the_image_context_menu() {
        use crate::crop::command_position;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut viewer = Viewer::new(&creation, OpenQueue::default());
        viewer.layout = Layout::FloatingControls;
        viewer.browser = false;
        let pixels = RgbaImage::new(480, 320);
        let texture = load_texture(&ctx, "Test image", &pixels);
        viewer.picture = Some((
            Arc::new(Decoded {
                pixels,
                format: "PNG".into(),
            }),
            texture,
        ));
        let stage = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000., 800.));
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_max(egui::Pos2::ZERO, stage.max)),
                    events,
                    ..Default::default()
                },
                |ctx| viewer.workspace(ctx),
            )
        };
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let popup_id = egui::Id::new("seyir-options");

        frame(vec![]);
        let more = hamburger(&frame(vec![]));
        let origin = stage.center() - egui::vec2(120., 60.);
        frame(vec![egui::Event::PointerMoved(origin)]);
        for pressed in [true, false] {
            frame(vec![egui::Event::PointerButton {
                pos: origin,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        let output = frame(vec![]);
        let edit = label(&output, "Edit").unwrap();
        frame(vec![egui::Event::PointerMoved(edit)]);
        frame(vec![]);
        let output = frame(vec![]);
        let left = label(&output, "90° left").expect("shared edit submenu");
        assert!(stage.contains(left));
        frame(vec![egui::Event::PointerMoved(left), click(left, true)]);
        frame(vec![click(left, false)]);
        assert!(egui::Popup::is_any_open(&ctx));
        let output = frame(vec![]);
        let reset = command_position(&output, "Reset rotation").unwrap();
        let right = label(&output, "90° right").unwrap();
        assert!(left.x < reset.x && reset.x < right.x);
        frame(vec![egui::Event::PointerMoved(reset), click(reset, true)]);
        frame(vec![click(reset, false)]);
        let reset = frame(vec![]);
        assert!(label(&reset, "0.0°").is_some());
        assert_eq!(label(&reset, "90° left"), Some(left));
        assert_eq!(label(&reset, "90° right"), Some(right));
        frame(vec![egui::Event::PointerMoved(left), click(left, true)]);
        frame(vec![click(left, false)]);
        let output = frame(vec![]);
        let angle = label(&output, "−90.0°")
            .or_else(|| label(&output, "-90.0°"))
            .unwrap();
        let rail = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.rect.width() > 90.
                        && r.rect.height() < 12.
                        && r.rect.left() < left.x
                        && r.rect.right() > left.x
                        && (r.rect.center().y - angle.y).abs() < 2. =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("rotation slider");
        let start = rail.center();
        frame(vec![egui::Event::PointerMoved(start), click(start, true)]);
        for delta in [10., 19., 28.] {
            frame(vec![egui::Event::PointerMoved(
                start + egui::vec2(delta, 0.),
            )]);
        }
        frame(vec![click(start + egui::vec2(28., 0.), false)]);
        let outside = stage.min + egui::vec2(4., 4.);
        frame(vec![
            egui::Event::PointerMoved(outside),
            click(outside, true),
        ]);
        frame(vec![click(outside, false)]);
        assert!(!egui::Popup::is_id_open(&ctx, popup_id));
        let mut choose = |name| {
            frame(vec![egui::Event::PointerMoved(more)]);
            frame(vec![click(more, true)]);
            frame(vec![click(more, false)]);
            frame(vec![]);
            let output = frame(vec![]);
            let pos =
                label(&output, name).unwrap_or_else(|| panic!("missing {name} in More Tools"));
            frame(vec![egui::Event::PointerMoved(pos), click(pos, true)]);
            frame(vec![click(pos, false)]);
            assert!(!egui::Popup::is_id_open(&ctx, popup_id));
        };
        choose("Undo"); // One step for the entire drag.
        choose("Undo"); // Undo the quarter turn.
        choose("Redo"); // Restore the quarter turn.
        assert_eq!(viewer.canvas.angle, -90.);
    }
}
