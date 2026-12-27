//! Layout choices and per-user settings shared by both platforms.
use crate::{canvas::TransitionStyle, theme};
use eframe::egui::{self, Color32, FontId, Rect, Stroke, StrokeKind, Ui, vec2};
use std::{fs, io, io::Write as _, path::Path, path::PathBuf};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Layout {
    #[default]
    StudioDesk,
    Filmstrip,
    ContactSheet,
    FocusMode,
    ToolRail,
    FloatingControls,
}

impl Layout {
    const ALL: [Self; 6] = [
        Self::StudioDesk,
        Self::Filmstrip,
        Self::ContactSheet,
        Self::FocusMode,
        Self::ToolRail,
        Self::FloatingControls,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::StudioDesk => "Studio Desk",
            Self::Filmstrip => "Filmstrip",
            Self::ContactSheet => "Contact Sheet",
            Self::FocusMode => "Focus Mode",
            Self::ToolRail => "Tool Rail",
            Self::FloatingControls => "Floating Controls",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::StudioDesk => "studio-desk",
            Self::Filmstrip => "filmstrip",
            Self::ContactSheet => "contact-sheet",
            Self::FocusMode => "focus-mode",
            Self::ToolRail => "tool-rail",
            Self::FloatingControls => "floating-controls",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::StudioDesk => "Side panels beside the canvas",
            Self::Filmstrip => "Neighboring images beneath the canvas",
            Self::ContactSheet => "Thumbnail grid with a large preview",
            Self::FocusMode => "Large canvas with floating controls",
            Self::ToolRail => "Vertical controls and a right-side folder",
            Self::FloatingControls => "Floating toolbar with a More Tools menu",
        }
    }

    pub(crate) fn uses_floating_browser(self) -> bool {
        matches!(self, Self::FocusMode | Self::FloatingControls)
    }

    pub(crate) fn initial_folder_visibility(self, docked_preference: Option<bool>) -> bool {
        !self.uses_floating_browser() && docked_preference.unwrap_or(true)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Preferences {
    pub layout: Layout,
    pub appearance: egui::ThemePreference,
    pub folder: Option<bool>,
    pub folder_covers: bool,
    pub show_hidden_folders: bool,
    pub favourites_collapsed: bool,
    pub image_info: bool,
    pub strip: bool,
    pub language: crate::i18n::Language,
    pub loop_browsing: bool,
    pub lock_zoom: bool,
    pub keep_position: bool,
    pub magnifier_percent: u16,
    pub magnifier_size: u16,
    pub magnifier_grid: bool,
    pub thumbnail_size: ThumbnailSize,
    pub browse_transition: TransitionStyle,
    pub slideshow: SlideshowDefaults,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SlideshowDefaults {
    pub presentation: Presentation,
    pub seconds: u32,
    pub repeat: bool,
    pub shuffle: bool,
    pub transition: TransitionStyle,
}

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Backdrop {
    #[default]
    Theme,
    Black,
    White,
    Color,
    Blur,
}

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Presentation {
    pub background: Backdrop,
    pub color: [u8; 3],
    pub filename: bool,
    pub date: bool,
    pub motion: bool,
}

impl Default for SlideshowDefaults {
    fn default() -> Self {
        Self {
            presentation: Presentation::default(),
            seconds: 3,
            repeat: true,
            shuffle: false,
            transition: TransitionStyle::Fade,
        }
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            layout: Layout::default(),
            appearance: egui::ThemePreference::System,
            folder: None,
            folder_covers: false,
            show_hidden_folders: false,
            favourites_collapsed: false,
            image_info: false,
            strip: false,
            language: Default::default(),
            loop_browsing: true,
            lock_zoom: false,
            keep_position: true,
            magnifier_percent: 100,
            magnifier_size: 212,
            magnifier_grid: false,
            thumbnail_size: ThumbnailSize::Medium,
            browse_transition: TransitionStyle::default(),
            slideshow: SlideshowDefaults::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum ThumbnailSize {
    Small,
    Medium,
    Large,
}

impl ThumbnailSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }

    pub fn scale(self) -> f32 {
        match self {
            Self::Small => 0.75,
            Self::Medium => 1.,
            Self::Large => 1.6,
        }
    }
}

impl Preferences {
    pub(crate) fn load() -> Self {
        let Some(path) = preference_path() else {
            return Self::default();
        };
        if path.exists() {
            return Self::load_at(&path);
        }
        Self {
            language: sys_locale::get_locale()
                .map(|v| crate::i18n::Language::from_locale(&v))
                .unwrap_or_default(),
            ..Self::default()
        }
    }

    pub(crate) fn save(self) -> io::Result<()> {
        let path = preference_path().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "Settings folder unavailable")
        })?;
        self.save_at(&path)
    }

    fn load_at(path: &Path) -> Self {
        let mut preferences = Self::default();
        let Ok(value) = fs::read_to_string(path) else {
            return preferences;
        };
        let mut lines = value.lines().map(str::trim);
        if let Some(id) = lines.next() {
            preferences.layout = Layout::ALL
                .into_iter()
                .find(|layout| layout.id() == id)
                .unwrap_or_default();
        }
        for setting in lines {
            let Some((key, value)) = setting.split_once('=') else {
                continue;
            };
            let transition = || {
                TransitionStyle::ALL
                    .into_iter()
                    .find(|style| style.id() == value)
            };
            match key {
                "appearance" => {
                    preferences.appearance = match value {
                        "light" => egui::ThemePreference::Light,
                        "dark" => egui::ThemePreference::Dark,
                        _ => egui::ThemePreference::System,
                    };
                }
                "language" => {
                    preferences.language = crate::i18n::Language::ALL
                        .iter()
                        .copied()
                        .find(|lang| lang.id() == value)
                        .unwrap_or_default()
                }
                "strip" => preferences.strip = value == "true",
                "folder" => preferences.folder = show_or_hide(value),
                "show-hidden-folders" => preferences.show_hidden_folders = value == "true",
                "folder-covers" => preferences.folder_covers = value == "true",
                "favourites-collapsed" => preferences.favourites_collapsed = value == "true",
                "image-info" => preferences.image_info = show_or_hide(value).unwrap_or(false),
                "lock-zoom" => preferences.lock_zoom = value == "true",
                "keep-position" => preferences.keep_position = value != "false",
                "magnifier-percent" => {
                    if let Ok(percent) = value.parse::<u16>() {
                        preferences.magnifier_percent = percent.clamp(100, 800);
                    }
                }
                "magnifier-size" => {
                    if let Ok(size) = value.parse::<u16>() {
                        preferences.magnifier_size = size.clamp(156, 420);
                    }
                }
                "magnifier-grid" => preferences.magnifier_grid = value == "true",
                "thumbnail-size" => {
                    if let Some(size) = ThumbnailSize::ALL
                        .into_iter()
                        .find(|size| size.label() == value)
                    {
                        preferences.thumbnail_size = size;
                    }
                }
                "slideshow-presentation" => {
                    preferences.slideshow.presentation =
                        serde_json::from_str(value).unwrap_or_default();
                }
                "slideshow-shuffle" => preferences.slideshow.shuffle = value == "true",
                "loop-browsing" => {
                    if let Ok(enabled) = value.parse() {
                        preferences.loop_browsing = enabled;
                    }
                }
                "browse-transition" => {
                    preferences.browse_transition = transition().unwrap_or_default()
                }
                "slideshow-seconds" => {
                    if let Ok(seconds @ 1..=60) = value.parse() {
                        preferences.slideshow.seconds = seconds;
                    }
                }
                "slideshow-repeat" => {
                    if let Ok(repeat) = value.parse() {
                        preferences.slideshow.repeat = repeat;
                    }
                }
                "slideshow-transition" => {
                    if let Some(style) = transition() {
                        preferences.slideshow.transition = style;
                    }
                }
                _ => {}
            }
        }
        preferences
    }

    fn save_at(self, path: &Path) -> io::Result<()> {
        let parent = path.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Missing settings folder")
        })?;
        fs::create_dir_all(parent)?;
        let mut replacement = tempfile::NamedTempFile::new_in(parent)?;
        writeln!(replacement, "{}", self.layout.id())?;
        let appearance = match self.appearance {
            egui::ThemePreference::System => "system",
            egui::ThemePreference::Light => "light",
            egui::ThemePreference::Dark => "dark",
        };
        writeln!(replacement, "appearance={appearance}")?;
        writeln!(replacement, "loop-browsing={}", self.loop_browsing)?;
        writeln!(replacement, "language={}", self.language.id())?;
        writeln!(replacement, "strip={}", self.strip)?;
        writeln!(replacement, "folder-covers={}", self.folder_covers)?;
        writeln!(
            replacement,
            "show-hidden-folders={}",
            self.show_hidden_folders
        )?;
        writeln!(
            replacement,
            "favourites-collapsed={}",
            self.favourites_collapsed
        )?;
        if let Some(visible) = self.folder {
            writeln!(
                replacement,
                "folder={}",
                if visible { "show" } else { "hide" }
            )?;
        }
        if self.image_info {
            writeln!(replacement, "image-info=show")?;
        }
        writeln!(
            replacement,
            "browse-transition={}",
            self.browse_transition.id()
        )?;
        writeln!(
            replacement,
            "slideshow-presentation={}",
            serde_json::to_string(&self.slideshow.presentation)?
        )?;
        writeln!(replacement, "slideshow-seconds={}", self.slideshow.seconds)?;
        writeln!(replacement, "lock-zoom={}", self.lock_zoom)?;
        writeln!(replacement, "keep-position={}", self.keep_position)?;
        writeln!(replacement, "magnifier-percent={}", self.magnifier_percent)?;
        writeln!(replacement, "magnifier-size={}", self.magnifier_size)?;
        writeln!(replacement, "magnifier-grid={}", self.magnifier_grid)?;
        writeln!(
            replacement,
            "thumbnail-size={}",
            self.thumbnail_size.label()
        )?;
        writeln!(replacement, "slideshow-shuffle={}", self.slideshow.shuffle)?;
        writeln!(replacement, "slideshow-repeat={}", self.slideshow.repeat)?;
        writeln!(
            replacement,
            "slideshow-transition={}",
            self.slideshow.transition.id()
        )?;
        replacement.as_file().sync_all()?;
        replacement.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}

fn show_or_hide(value: &str) -> Option<bool> {
    match value {
        "show" => Some(true),
        "hide" => Some(false),
        _ => None,
    }
}

fn preference_path() -> Option<PathBuf> {
    crate::path_list::config_path("layout")
}

pub(crate) fn choices(ui: &mut Ui, current: Layout) -> Option<Layout> {
    let mut selection = None;
    ui.scope(|ui| {
        let gap = 7.;
        let width = (ui.available_width() - 2. * gap) / 3.;
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for row in Layout::ALL.chunks(3) {
            ui.horizontal(|ui| {
                for &layout in row {
                    if choice(ui, layout, current, width) && layout != current {
                        selection = Some(layout);
                    }
                }
            });
        }
    });
    selection
}

fn choice(ui: &mut Ui, layout: Layout, current: Layout, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 59.), egui::Sense::click());
    let selected = layout == current;
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            response.enabled(),
            selected,
            format!(
                "{} · {}",
                crate::i18n::tr(layout.name()),
                crate::i18n::tr(layout.description())
            ),
        )
    });
    let visual = ui.visuals();
    let accent = visual.selection.stroke.color;
    let surface = visual.window_fill();
    let (tint, ink) = theme::selected_tool_colors(surface, accent, visual.text_color());
    let fill = if selected {
        visual.selection.bg_fill
    } else if response.hovered() {
        tint
    } else {
        surface
    };
    let border = if response.has_focus() {
        Stroke::new(1.8_f32, accent)
    } else if selected {
        visual.selection.stroke
    } else {
        visual.window_stroke
    };
    ui.painter().rect(rect, 6, fill, border, StrokeKind::Inside);
    diagram(ui, layout, rect.center_top() + vec2(0., 23.), tint, ink);
    let label = crate::i18n::tr(layout.name());
    ui.painter().with_clip_rect(rect).text(
        rect.center_bottom() - vec2(0., 7.),
        egui::Align2::CENTER_BOTTOM,
        label,
        FontId::proportional(theme::caption_size(ui, label, 11., width - 6.)),
        visual.text_color(),
    );
    if selected {
        let center = rect.right_top() + vec2(-12., 11.);
        ui.painter().add(egui::Shape::line(
            vec![
                center + vec2(-3.5, 0.),
                center + vec2(-1., 2.5),
                center + vec2(3.5, -2.5),
            ],
            Stroke::new(1.45_f32, ink),
        ));
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(crate::i18n::tr(layout.description()))
        .clicked()
}

fn diagram(ui: &Ui, layout: Layout, center: egui::Pos2, fill: Color32, ink: Color32) {
    let picture = ui.painter();
    let scale = 1.65;
    let frame = Rect::from_center_size(center, vec2(19., 15.) * scale);
    picture.rect(
        frame,
        3,
        fill,
        Stroke::new(1.4_f32, ink),
        StrokeKind::Inside,
    );
    let block = |x, y, w, h| {
        let at = frame.min + vec2(x, y) * scale;
        picture.rect_filled(Rect::from_min_size(at, vec2(w, h) * scale), 0.9, ink);
    };
    match layout {
        Layout::StudioDesk => {
            block(2.5, 2.5, 2.75, 10.);
            block(13.75, 2.5, 2.75, 10.);
        }
        Layout::Filmstrip => {
            for x in [2.5, 7.75, 13.] {
                block(x, 9.5, 3.5, 3.);
            }
        }
        Layout::ContactSheet => {
            for (x, y) in [(2.5, 2.5), (7., 2.5), (2.5, 8.5), (7., 8.5)] {
                block(x, y, 3.25, 4.);
            }
        }
        Layout::FocusMode => block(5.5, 9.5, 8., 2.75),
        Layout::ToolRail => {
            for y in [2.5, 6.25, 10.] {
                block(2.5, y, 2.5, 2.5);
            }
            block(13.75, 2.5, 2.75, 10.);
        }
        Layout::FloatingControls => {
            block(4., 9.5, 11., 2.75);
            block(8., 5., 7., 2.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Layout, Preferences};

    #[test]
    fn floating_browsers_start_hidden_with_existing_docked_preferences() {
        for layout in [Layout::FocusMode, Layout::FloatingControls] {
            assert!(!layout.initial_folder_visibility(None));
            assert!(!layout.initial_folder_visibility(Some(true)));
        }
        assert!(Layout::StudioDesk.initial_folder_visibility(None));
        assert!(!Layout::StudioDesk.initial_folder_visibility(Some(false)));
    }

    #[test]
    fn all_language_ids_round_trip_and_unknown_values_fall_back_to_english() {
        use crate::i18n::Language;
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("settings");
        for &language in Language::ALL {
            let prefs = Preferences {
                language,
                ..Default::default()
            };
            prefs.save_at(&file).unwrap();
            assert_eq!(Preferences::load_at(&file), prefs);
        }
        std::fs::write(&file, "filmstrip\nlanguage=unknown\n").unwrap();
        let prefs = Preferences::load_at(&file);
        assert_eq!(prefs.language, Language::English);
        assert_eq!(prefs.layout, Layout::Filmstrip);
    }

    #[test]
    fn magnifier_settings_use_safe_limits_and_defaults_for_existing_installations() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("layout");
        let read = |settings: &str| {
            std::fs::write(&path, format!("filmstrip\n{settings}")).unwrap();
            let p = Preferences::load_at(&path);
            (p.magnifier_percent, p.magnifier_size, p.magnifier_grid)
        };
        assert_eq!(read("lock-zoom=true"), (100, 212, false));
        assert_eq!(
            read("magnifier-percent=NaN\nmagnifier-size=bad\nmagnifier-grid=invalid"),
            (100, 212, false)
        );
        assert_eq!(
            read("magnifier-percent=0\nmagnifier-size=8"),
            (100, 156, false)
        );
        assert_eq!(
            read("magnifier-percent=1000\nmagnifier-size=888\nmagnifier-grid=true"),
            (800, 420, true)
        );
    }

    #[test]
    fn layout_preference_survives_replacement_and_defaults_when_missing_or_invalid() {
        let directory = tempfile::tempdir().unwrap();
        let setting = directory.path().join("config/layout");
        assert_eq!(Preferences::load_at(&setting), Preferences::default());
        for layout in Layout::ALL {
            let preferences = Preferences {
                layout,
                appearance: eframe::egui::ThemePreference::Dark,
                folder: Some(false),
                folder_covers: true,
                show_hidden_folders: true,
                favourites_collapsed: true,
                image_info: true,
                strip: true,
                language: crate::i18n::Language::Portuguese,
                loop_browsing: false,
                lock_zoom: true,
                keep_position: false,
                magnifier_percent: 375,
                magnifier_size: 312,
                magnifier_grid: true,
                thumbnail_size: super::ThumbnailSize::Large,
                browse_transition: crate::canvas::TransitionStyle::Wipe,
                slideshow: super::SlideshowDefaults {
                    presentation: super::Presentation {
                        background: super::Backdrop::Blur,
                        filename: true,
                        date: true,
                        motion: true,
                        color: [24, 18, 31],
                    },
                    seconds: 16,
                    repeat: false,
                    shuffle: true,
                    transition: crate::canvas::TransitionStyle::Push,
                },
            };
            preferences.save_at(&setting).unwrap();
            assert_eq!(Preferences::load_at(&setting), preferences);
        }
        std::fs::write(&setting, "filmstrip\n").unwrap();
        assert_eq!(
            Preferences::load_at(&setting),
            Preferences {
                layout: Layout::Filmstrip,
                ..Preferences::default()
            }
        );
        std::fs::write(&setting, "filmstrip\nappearance=unknown\nfolder=hide").unwrap();
        let recovered = Preferences::load_at(&setting);
        assert_eq!(recovered.appearance, eframe::egui::ThemePreference::System);
        assert_eq!(recovered.layout, Layout::Filmstrip);
        assert_eq!(recovered.folder, Some(false));
        std::fs::write(&setting, "unknown layout").unwrap();
        assert_eq!(Preferences::load_at(&setting), Preferences::default());
    }
}
