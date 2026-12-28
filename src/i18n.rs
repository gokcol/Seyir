//! Localize UI copy only. Paths, preference keys and user input stay unchanged.
use eframe::egui;
use std::{borrow::Cow, cell::Cell, collections::HashMap, sync::OnceLock};

struct Label {
    native: &'static str,
    painted: Cow<'static, str>,
}
type Catalog = HashMap<&'static str, Label>;

// One lazy dictionary per locale. Switching languages never touches the filesystem.
// Each UTF-8 line pairs an English source key and a translation, separated by a tab.
macro_rules! languages {
    ($($variant:ident => ($id:literal, $name:literal, $fallback:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub(crate) enum Language {
            #[default]
            English,
            $($variant),+
        }

        impl Language {
            pub(crate) const ALL: &'static [Self] = &[Self::English, $(Self::$variant),+];

            pub(crate) fn id(self) -> &'static str {
                match self {
                    Self::English => "en",
                    $(Self::$variant => $id),+
                }
            }

            fn name(self) -> &'static str {
                match self {
                    Self::English => "English",
                    $(Self::$variant => $name),+
                }
            }

            fn fallback_name(self) -> &'static str {
                match self {
                    Self::English => "English",
                    $(Self::$variant => $fallback),+
                }
            }

            fn catalog(self) -> Option<&'static Catalog> {
                match self {
                    Self::English => None,
                    $(Self::$variant => {
                        static DICT: OnceLock<Catalog> = OnceLock::new();
                        Some(DICT.get_or_init(|| self.parse(include_str!(concat!("locales/", $id, ".tsv")))))
                    }),+
                }
            }
        }
    };
}

languages! {
    BritishEnglish => ("en-GB", "English (GB)", "English (GB)"),
    German => ("de", "Deutsch", "German"),
    Spanish => ("es", "Español", "Spanish"),
    French => ("fr", "Français", "French"),
    Italian => ("it", "Italiano", "Italian"),
    Dutch => ("nl", "Nederlands", "Dutch"),
    Norwegian => ("nb", "Norsk bokmål", "Norwegian (Bokmål)"),
    Polish => ("pl", "Polski", "Polish"),
    Portuguese => ("pt-BR", "Português (BR)", "Portuguese (Brazil)"),
    Finnish => ("fi", "Suomi", "Finnish"),
    Swedish => ("sv", "Svenska", "Swedish"),
    Vietnamese => ("vi", "Tiếng Việt", "Vietnamese"),
    Turkish => ("tr", "Türkçe", "Turkish"),
    Greek => ("el", "Ελληνικά", "Greek"),
    Bulgarian => ("bg", "Български", "Bulgarian"),
    Russian => ("ru", "Русский", "Russian"),
    Hebrew => ("he", "עברית", "Hebrew"),
    Arabic => ("ar", "العربية", "Arabic"),
    Thai => ("th", "ไทย", "Thai"),
    Chinese => ("zh-CN", "简体中文", "Chinese (Simplified)"),
    Japanese => ("ja", "日本語", "Japanese"),
    Korean => ("ko", "한국어", "Korean"),
}

impl Language {
    pub(crate) fn from_locale(locale: &str) -> Self {
        let locale = locale
            .split(['.', '@'])
            .next()
            .unwrap_or_default()
            .replace('_', "-");
        if let Some(&lang) = Self::ALL
            .iter()
            .find(|lang| lang.id().eq_ignore_ascii_case(&locale))
        {
            return lang;
        }
        let code = locale.split('-').next().unwrap_or_default();
        if code.eq_ignore_ascii_case("no") {
            return Self::Norwegian;
        }
        Self::ALL
            .iter()
            .copied()
            .find(|lang| {
                let id = lang.id();
                id.split_once('-')
                    .map_or(id, |(base, _)| base)
                    .eq_ignore_ascii_case(code)
            })
            .unwrap_or_default()
    }

    pub(crate) fn is_english(self) -> bool {
        matches!(self, Self::English | Self::BritishEnglish)
    }

    pub(crate) fn activate(self) {
        LANGUAGE.set(self);
    }

    pub(crate) fn rtl(self) -> bool {
        matches!(self, Self::Arabic | Self::Hebrew)
    }

    fn parse(self, source: &'static str) -> Catalog {
        let arabic = (self == Self::Arabic).then(arabic_shaper);
        source
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(key, native)| {
                let painted = if self.rtl() {
                    Cow::Owned(visual_order(native, arabic))
                } else {
                    Cow::Borrowed(native)
                };
                (key, Label { native, painted })
            })
            .collect()
    }

    /// Show the English heading as a way back after selecting an unfamiliar language.
    /// The caller loads the additional script fonts only while this popup is visible.
    pub(crate) fn picker(&mut self, ui: &mut egui::Ui) -> bool {
        ui.horizontal(|ui| {
            ui.strong(tr("Language"));
            if !self.is_english() {
                ui.weak("Language");
            }
        });
        let ctx = ui.ctx().clone();
        let name = |lang: Language| {
            let text = lang.display_name();
            if ctx.fonts_mut(|f| f.has_glyphs(&egui::FontId::proportional(13.), text)) {
                text
            } else {
                lang.fallback_name()
            }
        };
        egui::ComboBox::from_id_salt("interface-language")
            .selected_text(name(*self))
            .width(ui.available_width())
            .height(240.)
            .show_ui(ui, |ui| {
                for &choice in Self::ALL {
                    ui.selectable_value(self, choice, name(choice));
                }
            })
            .inner
            .is_some()
    }

    fn display_name(self) -> &'static str {
        static ARABIC: OnceLock<String> = OnceLock::new();
        static HEBREW: OnceLock<String> = OnceLock::new();
        match self {
            Self::Arabic => ARABIC.get_or_init(|| visual_order(self.name(), Some(arabic_shaper()))),
            Self::Hebrew => HEBREW.get_or_init(|| visual_order(self.name(), None)),
            _ => self.name(),
        }
    }
}

// egui lays out glyphs in input order. Only convert our own static labels.
// Native menus and file pickers do their own shaping and bidi layout.
fn arabic_shaper() -> &'static arabic_reshaper::ArabicReshaper<'static> {
    static SHAPER: OnceLock<arabic_reshaper::ArabicReshaper<'static>> = OnceLock::new();
    SHAPER.get_or_init(arabic_reshaper::ArabicReshaper::new)
}

fn visual_order(text: &str, arabic: Option<&arabic_reshaper::ArabicReshaper<'_>>) -> String {
    // Keyboard hints (including punctuation such as Ctrl+,) stay left-to-right.
    if let Some((label, hint)) = text.split_once(" · ") {
        return format!("{hint} · {}", visual_order(label, arabic));
    }
    let shaped = arabic.map(|shaper| shaper.reshape(text));
    let text = shaped.as_deref().unwrap_or(text);
    let info = unicode_bidi::ParagraphBidiInfo::new(text, Some(unicode_bidi::Level::rtl()));
    let (levels, runs) = info.visual_runs(0..text.len());
    let mut out = String::with_capacity(text.len());
    for run in runs {
        if levels[run.start].is_rtl() {
            out.extend(
                text[run]
                    .chars()
                    .rev()
                    .map(|ch| unicode_bidi_mirroring::get_mirrored(ch).unwrap_or(ch)),
            );
        } else {
            out.push_str(&text[run]);
        }
    }
    out.replace("°90", "90°")
}

thread_local! { static LANGUAGE: Cell<Language> = const { Cell::new(Language::English) }; }

pub(crate) fn current() -> Language {
    LANGUAGE.get()
}

fn lookup(key: &str) -> Option<&'static Label> {
    let catalog = current().catalog()?;
    // Native menus and in-app controls use different capitalization.
    let key = match key {
        "Open an image" => "Open image",
        "Save image" => "Save Image",
        "Copy image" => "Copy Image",
        "Light & Color…" => "Light && Color…",
        "Blur & Pixelate…" => "Blur && Pixelate…",
        "Shadows & Highlights…" => "Shadows && Highlights…",
        "Rotate right 90°" => "Rotate Right 90°",
        "Compare side by side" => "Compare Side by Side",
        "Lock zoom while browsing" => "Lock Zoom While Browsing",
        "Fit image" => "Fit Image",
        "Actual pixels" => "Actual Pixels",
        "Zoom in" => "Zoom In",
        "Zoom out" => "Zoom Out",
        "Hide folder browser" => "Hide Folder Browser",
        "Image properties" => "Image Properties",
        "Full screen" => "Full Screen",
        "Full Screen · F11" => "Full screen · F11",
        "Exit Full Screen · F11" => "Exit full screen · F11",
        "Next Image" => "Next image",
        "Previous Image" => "Previous image",
        "Previous Image · Left arrow" => "Previous image · Left arrow",
        "Next Image · Right arrow" => "Next image · Right arrow",
        _ => key,
    };
    catalog.get(key)
}

pub(crate) fn native(text: &str) -> &str {
    lookup(text).map_or(text, |label| label.native)
}

pub(crate) fn paint_command(text: &str) -> String {
    if current().rtl()
        && let Some((title, context)) = text.split_once("   ·   ")
    {
        return format!("{}   ·   {}", paint_command(context), paint_command(title));
    }
    match current() {
        Language::Arabic => visual_order(text, Some(arabic_shaper())),
        Language::Hebrew => visual_order(text, None),
        _ => text.to_owned(),
    }
}

pub(crate) fn tr(text: &str) -> &str {
    lookup(text).map_or(text, |label| label.painted.as_ref())
}

/// Wrap long messages before reordering lines. Reordering an entire paragraph
/// first would place its final words at the top of a narrow dialog.
pub(crate) fn paragraph(ui: &mut egui::Ui, key: &str, weak: bool) {
    let color = if weak {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().text_color()
    };
    if !current().rtl() {
        ui.colored_label(color, tr(key));
        return;
    }
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text = native(key);
    let shaped = (current() == Language::Arabic).then(|| arabic_shaper().reshape(text));
    let rows = ui.painter().layout(
        shaped.unwrap_or_else(|| text.to_owned()),
        font,
        color,
        ui.available_width(),
    );
    let lines = rows
        .rows
        .iter()
        .map(|row| visual_order(row.text().trim(), None))
        .collect::<Vec<_>>();
    let label = egui::Label::new(egui::RichText::new(lines.join("\n")).color(color))
        .halign(egui::Align::RIGHT);
    ui.with_layout(egui::Layout::top_down(egui::Align::RIGHT), |ui| {
        ui.add(label)
    });
}

/// Count nouns have additional forms in the Slavic languages. Keep the
/// original numeric values visible even for zero and dual counts.
pub(crate) fn count_label(count: usize, folder: bool) -> String {
    use Language::*;
    let language = current();
    let singular = match language {
        Russian => count % 10 == 1 && count % 100 != 11,
        Arabic => count != 0 && !(3..=10).contains(&(count % 100)),
        _ => count == 1,
    };
    let few = (2..=4).contains(&(count % 10)) && !(12..=14).contains(&(count % 100));
    let label = match (language, folder) {
        (Russian, false) if few => "изображения",
        (Russian, true) if few => "папки",
        (Polish, false) if few => "obrazy",
        (Polish, true) if few => "foldery",
        (Arabic, _) if count == 2 => {
            let dual = if folder {
                "مجلدان"
            } else {
                "صورتان"
            };
            return format!("{} {count}", visual_order(dual, Some(arabic_shaper())));
        }
        (_, false) if singular => tr("image"),
        (_, true) if singular => tr("folder"),
        (_, false) => tr("images"),
        (_, true) => tr("folders"),
    };
    match language {
        Hebrew | Arabic => format!("{label} {count}"),
        Chinese | Japanese => format!("{count}{label}"),
        _ => format!("{count} {label}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_opens_selects_and_closes() {
        let ctx = egui::Context::default();
        Language::English.activate();
        crate::theme::install_ui_font(&ctx, false);
        let mut choice = Language::English;
        let mut render = |events| {
            let mut open = false;
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(360., 420.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        open = choice.picker(ui);
                    });
                    crate::theme::install_ui_font(ctx, open);
                },
            );
            (out, open)
        };
        for label in ["English", "Français"] {
            let (out, _) = render(vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            for pressed in [true, false] {
                render(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            render(vec![]);
        }
        assert!(!render(vec![]).1);
        assert_eq!(choice, Language::French);
    }

    #[test]
    fn folder_counts_use_local_forms() {
        Language::Polish.activate();
        assert_eq!(count_label(2, true), "2 foldery");
        assert_eq!(count_label(12, true), "12 folderów");
        Language::Russian.activate();
        assert_eq!(count_label(21, false), "21 изображение");
        assert_eq!(count_label(22, false), "22 изображения");
        Language::Arabic.activate();
        for (n, key) in [
            (0, "images"),
            (1, "image"),
            (3, "images"),
            (10, "images"),
            (11, "image"),
            (100, "image"),
            (102, "image"),
            (103, "images"),
        ] {
            assert_eq!(count_label(n, false), format!("{} {n}", tr(key)));
        }
        assert_eq!(visual_order("תמונה (42)", None), "(42) הנומת");
        assert_eq!(visual_order("תמונה [ABC]", None), "[ABC] הנומת");
        Language::Chinese.activate();
        assert_eq!(count_label(11, false), "11张图片");
        Language::English.activate();
        assert_eq!(count_label(1, false), "1 image");
    }

    #[test]
    fn long_rtl_prompt_starts_with_the_first_words_on_the_top_line() {
        let ctx = egui::Context::default();
        Language::Hebrew.activate();
        crate::theme::install_ui_font(&ctx, false);
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(142., 240.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    paragraph(ui, "Save your edits before leaving this image?", false);
                });
            },
        );
        let text = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .unwrap();
        assert!(text.lines().count() > 1, "width text={text:?}");
        assert!(text.lines().next().unwrap().ends_with("רומשל"), "{text}");
        assert!(text.lines().last().unwrap().starts_with('?'), "{text}");
        Language::English.activate();
    }

    #[test]
    fn region_and_language_fallbacks_keep_english_preferences_distinct() {
        use Language::*;
        for (locale, expected) in [
            ("en_GB.UTF-8", BritishEnglish),
            ("EN-gb", BritishEnglish),
            ("en", English),
            ("en-US", English),
            ("en-AU", English),
            ("el_GR", Greek),
            ("nl-BE", Dutch),
            ("sv-SE", Swedish),
            ("nb-NO", Norwegian),
            ("no_NO", Norwegian),
            ("fi-FI", Finnish),
        ] {
            assert_eq!(Language::from_locale(locale), expected, "{locale}");
        }
        BritishEnglish.activate();
        assert_eq!(tr("Light & Color"), "Light & Colour");
        assert_eq!(native("Light && Color…"), "Light && Colour…");
        Finnish.activate();
        assert_eq!(count_label(1, false), "1 kuva");
        assert_eq!(count_label(2, false), "2 kuvaa");
        English.activate();
        assert_eq!(tr("Light & Color"), "Light & Color");
    }

    #[test]
    fn all_catalogs_match_and_are_declared_in_the_windows_package() {
        let manifest =
            roxmltree::Document::parse(include_str!("../packaging/windows/msix/AppxManifest.xml"))
                .unwrap();
        let resources: Vec<_> = manifest
            .descendants()
            .filter_map(|node| node.attribute("Language"))
            .collect();
        let baseline = Language::Turkish.catalog().unwrap();
        assert_eq!(Language::ALL.len(), 23);
        assert_eq!(Language::ALL.len(), resources.len());
        let mut seen = std::collections::HashSet::new();
        for &lang in Language::ALL {
            assert!(seen.insert(lang.id()));
            assert!(
                resources
                    .iter()
                    .any(|&id| id == lang.id() || id.split('-').next() == Some(lang.id())),
                "{lang:?}"
            );
            if let Some(catalog) = lang.catalog() {
                assert_eq!(catalog.len(), baseline.len(), "{lang:?}");
                for &key in baseline.keys() {
                    let value = &catalog[key];
                    assert!(
                        !value.native.trim().is_empty() && !value.native.contains('\t'),
                        "{lang:?}: {key}"
                    );
                    assert!(
                        !value.painted.is_empty() && !value.painted.contains('�'),
                        "{lang:?}: {key}"
                    );
                }
            }
        }
    }

    #[test]
    fn native_and_painted_labels_keep_numbers_and_shortcuts_readable() {
        Language::Hebrew.activate();
        assert_eq!(native("File"), "קובץ");
        assert_eq!(tr("File"), "ץבוק");
        for lang in [Language::Hebrew, Language::Arabic] {
            lang.activate();
            assert!(tr("Settings · Ctrl+,").starts_with("Ctrl+,"));
            assert!(tr("Rotate Left 90°").contains("90°"));
            assert!(tr("Edit in Bediz").contains("Bediz"));
            assert_eq!(tr("صور/תמונות.jpg"), "صور/תמונות.jpg");
        }
        assert_eq!(native("File"), "ملف");
        assert!(
            tr("File")
                .chars()
                .all(|c| ('\u{fe70}'..='\u{fefc}').contains(&c))
        );
        Language::English.activate();
    }

    #[test]
    fn languages_switch_without_changing_unrecognized_text() {
        for (lang, file, strip) in [
            (Language::Turkish, "Dosya", "Film şeridi"),
            (Language::Portuguese, "Arquivo", "Tira de fotos"),
            (Language::English, "File", "Filmstrip"),
        ] {
            lang.activate();
            assert_eq!(tr("File"), file);
            assert_eq!(tr("Filmstrip"), strip);
            assert_eq!(tr("Costa 01.jpg"), "Costa 01.jpg");
        }
    }

    // Windows CI runners can lack optional East Asian system font packs.
    #[cfg(target_os = "macos")]
    #[test]
    fn installed_ui_fonts_cover_translations() {
        let ctx = egui::Context::default();
        let mut errors = Vec::new();
        for &lang in Language::ALL {
            lang.activate();
            crate::theme::install_ui_font(&ctx, lang == Language::English);
            let _ = ctx.run(Default::default(), |ctx| {
                let mut chars = std::collections::BTreeSet::new();
                if let Some(dict) = lang.catalog() {
                    for label in dict.values() {
                        chars.extend(label.painted.chars());
                    }
                } else {
                    for choice in Language::ALL {
                        chars.extend(choice.display_name().chars());
                    }
                }
                let font = egui::FontId::proportional(13.);
                ctx.fonts_mut(|fonts| chars.retain(|&c| !fonts.has_glyph(&font, c)));
                if !chars.is_empty() {
                    errors.push((lang, chars.into_iter().collect::<String>()));
                }
            });
        }
        Language::English.activate();
        assert!(errors.is_empty(), "Missing glyphs: {errors:?}");
    }
}
