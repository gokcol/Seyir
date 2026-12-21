//! Offline Twemoji artwork (CC BY 4.0) and Unicode emoji names / CLDR keywords.
//! See assets/emoji and scripts/emoji_catalog.py for source, license and generation.
use crate::i18n::{self, tr};
use eframe::egui::{self, Ui};
use image::RgbaImage;
use std::{io::Read, sync::OnceLock};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

const GROUPS: [&str; 10] = [
    "All",
    "Smileys & Emotion",
    "People & Body",
    "Animals & Nature",
    "Food & Drink",
    "Travel & Places",
    "Activities",
    "Objects",
    "Symbols",
    "Flags",
];
const TONES: [&str; 8] = [
    "All",
    "Default",
    "Light skin tone",
    "Medium-light skin tone",
    "Medium skin tone",
    "Medium-dark skin tone",
    "Dark skin tone",
    "Mixed skin tones",
];

struct Emoji {
    group: usize,
    tone: usize,
    symbol: &'static str,
    title: &'static str,
    svg: &'static str,
}

fn inflate(bytes: &[u8]) -> String {
    let mut text = String::new();
    flate2::read::ZlibDecoder::new(bytes)
        .read_to_string(&mut text)
        .expect("embedded emoji catalog");
    text
}

fn catalog() -> &'static [Emoji] {
    static DATA: OnceLock<String> = OnceLock::new();
    static ITEMS: OnceLock<Vec<Emoji>> = OnceLock::new();
    ITEMS.get_or_init(|| {
        DATA.get_or_init(|| inflate(include_bytes!("../assets/emoji/catalog.z")))
            .lines()
            .map(|line| {
                let mut parts = line.splitn(5, '\t');
                Emoji {
                    group: parts.next().unwrap().parse().unwrap(),
                    tone: parts.next().unwrap().parse().unwrap(),
                    symbol: parts.next().unwrap(),
                    title: parts.next().unwrap(),
                    svg: parts.next().unwrap(),
                }
            })
            .collect()
    })
}

pub(super) fn render(index: usize, size: u32) -> Result<RgbaImage, String> {
    let svg = catalog()[index].svg.replacen(
        "<svg ",
        &format!("<svg width=\"{size}\" height=\"{size}\" "),
        1,
    );
    crate::decode::decode_svg(svg.as_bytes())
}

fn fold(text: &str) -> String {
    text.to_lowercase()
        .nfd()
        .filter(|c| !is_combining_mark(*c) && *c != '\u{fe0f}')
        .collect()
}

struct Name {
    label: String,
    terms: String,
}

fn names(lang: &str) -> &'static [Name] {
    macro_rules! dictionaries {
        ($($code:literal),+) => {
            match lang {
                $($code=>{
                    static NAMES:OnceLock<Vec<Name>>=OnceLock::new();
                    NAMES.get_or_init(||{
                        let local=inflate(include_bytes!(concat!("../assets/emoji/",$code,".z")));
                        catalog().iter().zip(local.lines()).map(|(entry,line)|{
                            let (title,_)=line.split_once('\t').unwrap();
                            let label=if title.is_empty() || entry.tone>0 {entry.title}else{title}.to_owned();
                            let terms=fold(&format!("{} {} {}",entry.symbol,entry.title,line));
                            Name{label,terms}
                        }).collect()
                    })
                },)+
                _=>unreachable!("unsupported language")
            }
        }
    }
    dictionaries!(
        "en", "de", "es", "fr", "it", "pl", "pt-BR", "vi", "tr", "bg", "ru", "he", "ar", "th",
        "zh-CN", "ja", "ko"
    )
}

#[derive(Clone, Default)]
struct Search {
    query: String,
    group: usize,
    tone: usize,
}
impl Search {
    fn matches(&self, lang: &str) -> Vec<usize> {
        let names = names(lang);
        let query = fold(&self.query);
        let words: Vec<_> = query.split_whitespace().collect();
        catalog()
            .iter()
            .enumerate()
            .filter(|(i, item)| {
                (self.group == 0 || item.group + 1 == self.group)
                    && (self.tone == 0 || item.tone + 1 == self.tone)
                    && words.iter().all(|w| names[*i].terms.contains(w))
            })
            .map(|(i, _)| i)
            .collect()
    }
}

fn thumb(ui: &Ui, idx: usize) -> Option<egui::TextureHandle> {
    let key = egui::Id::new(("area-emoji", idx));
    ui.ctx()
        .data_mut(|data| data.get_temp::<egui::TextureHandle>(key))
        .or_else(|| {
            let texture = super::super::load_texture(ui.ctx(), "emoji", &render(idx, 64).ok()?);
            ui.ctx()
                .data_mut(|data| data.insert_temp(key, texture.clone()));
            Some(texture)
        })
}

fn filter(ui: &mut Ui, id: &str, value: &mut usize, options: &[&str]) {
    egui::ComboBox::from_id_salt(id)
        .width(164.)
        .truncate()
        .selected_text(tr(options[*value]))
        .show_ui(ui, |ui| {
            for (idx, label) in options.iter().enumerate() {
                ui.selectable_value(value, idx, tr(label));
            }
        });
}

pub(super) fn description(idx: usize) -> &'static str {
    &names(i18n::current().id())[idx].label
}

pub(super) fn picker(ui: &mut Ui, current: Option<usize>, open: bool) -> usize {
    let mut selected = current.unwrap_or(0);
    let lang = i18n::current().id();
    let labels = names(lang);
    let response = ui
        .horizontal(|ui| {
            if let Some(texture) = thumb(ui, selected) {
                ui.image((texture.id(), egui::Vec2::splat(26.)));
            }
            ui.button(format!("{}   ▾", tr("Choose Emoji")))
                .on_hover_text(&labels[selected].label)
        })
        .inner;
    let id = response.id.with("emoji-library");
    if open || response.clicked() {
        egui::Popup::toggle_id(ui.ctx(), id);
    }
    egui::Popup::from_response(&response)
        .id(id)
        .open_memory(None)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(354.);
            let mut search = ui
                .data_mut(|data| data.get_temp::<Search>(id))
                .unwrap_or_default();
            let field = ui.add(
                egui::TextEdit::singleline(&mut search.query)
                    .desired_width(345.)
                    .hint_text(tr("Search emoji…")),
            );
            if open || response.clicked() {
                field.request_focus();
            }
            ui.horizontal(|ui| {
                filter(ui, "group", &mut search.group, &GROUPS);
                filter(ui, "tone", &mut search.tone, &TONES);
            });
            let results = search.matches(lang);
            let scroll = egui::ScrollArea::vertical()
                .id_salt((&search.query, search.group, search.tone))
                .max_height((ui.ctx().content_rect().height() - 280.).clamp(92., 226.));
            if results.is_empty() {
                ui.label(tr("No matches"));
            }
            scroll.show_rows(ui, 34., results.len().div_ceil(9), |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        for &idx in results.iter().skip(row * 9).take(9) {
                            if let Some(texture) = thumb(ui, idx) {
                                let label = &labels[idx].label;
                                let image =
                                    egui::Image::new((texture.id(), egui::Vec2::splat(26.)))
                                        .alt_text(label.clone());
                                if ui
                                    .add_sized(
                                        [34., 34.],
                                        egui::Button::image(image).selected(idx == selected),
                                    )
                                    .on_hover_text(label)
                                    .clicked()
                                {
                                    selected = idx;
                                    ui.close();
                                }
                            }
                        }
                    });
                }
            });
            ui.horizontal(|ui| {
                ui.weak(format!("{} / {}", results.len(), catalog().len()));
                if ui.small_button(tr("Reset")).clicked() {
                    search = Search::default();
                }
                ui.menu_button("Twemoji · CC BY 4.0", |ui| {
                    ui.set_width(315.);
                    ui.hyperlink_to(
                        "Twemoji © Twitter and contributors",
                        "https://github.com/jdecked/twemoji",
                    );
                    ui.hyperlink_to("CC BY 4.0", "https://creativecommons.org/licenses/by/4.0/");
                    egui::ScrollArea::vertical()
                        .max_height(160.)
                        .show(ui, |ui| {
                            ui.label(include_str!("../assets/emoji/Unicode-LICENSE.txt"));
                        });
                });
            });
            ui.data_mut(|data| data.insert_temp(id, search));
        });
    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_area_emoji_all_languages_and_filters() {
        assert_eq!(catalog().len(), 3944);
        for lang in i18n::Language::ALL {
            assert_eq!(names(lang.id()).len(), catalog().len());
        }
        for (lang, query) in [
            ("en", "heart"),
            ("tr", "kalp"),
            ("fr", "coeur"),
            ("ja", "猫"),
            ("en", "🥳"),
        ] {
            let q = Search {
                query: query.into(),
                ..Default::default()
            };
            assert!(!q.matches(lang).is_empty(), "{lang} {query}");
        }
        for tone in 1..TONES.len() {
            let q = Search {
                group: 2,
                tone,
                ..Default::default()
            };
            assert!(!q.matches("en").is_empty());
            for index in q.matches("en") {
                assert_eq!(catalog()[index].tone + 1, tone);
            }
        }
    }

    #[test]
    fn edit_area_emoji_every_vector_renders() {
        for (index, item) in catalog().iter().enumerate() {
            let pixels = render(index, 32).unwrap();
            assert_eq!(pixels.dimensions(), (32, 32), "{}", item.title);
            assert!(pixels.pixels().any(|p| p[3] > 0), "{}", item.title);
        }
    }
}
