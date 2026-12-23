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

pub(super) fn valid_index(i: usize) -> bool {
    i < catalog().len()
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
        "zh-CN", "ja", "ko", "el", "nl", "sv", "nb", "fi", "en-GB"
    )
}

#[derive(Clone, Default)]
struct Search {
    query: String,
    group: usize,
    tone: usize,
    credits: bool,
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

const PEOPLE: usize = 2;

fn examples(symbols: &[&str]) -> Vec<usize> {
    symbols
        .iter()
        .map(|symbol| {
            catalog()
                .iter()
                .position(|item| item.symbol == *symbol)
                .unwrap_or(0)
        })
        .collect()
}

// Keep filters inline. A ComboBox opens a second popup, dismissing the
// library on the same click before the user can choose an option.
fn filter_row(ui: &mut Ui, heading: &str, value: &mut usize, labels: &[&str], icons: &[usize]) {
    ui.push_id(heading, |ui| {
        ui.horizontal(|ui| {
            ui.strong(tr(heading));
            if *value != 0 {
                ui.weak(tr(labels[*value]));
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            for (index, &title) in labels.iter().enumerate() {
                let label = tr(title);
                let button = if index == 0 {
                    egui::Button::new(egui::RichText::new(label).size(11.))
                } else if let Some(texture) = thumb(ui, icons[index - 1]) {
                    egui::Button::image(
                        egui::Image::new((texture.id(), egui::Vec2::splat(21.))).alt_text(label),
                    )
                } else {
                    continue;
                };
                let width = if index == 0 { 46. } else { 31. };
                let response =
                    ui.add_sized([width, 30.], button.selected(index == *value).truncate());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        *value == index,
                        format!("{} · {label}", tr(heading)),
                    )
                });
                if response.on_hover_text(label).clicked() {
                    *value = index;
                }
            }
        });
    });
}

fn filters(ui: &mut Ui, search: &mut Search) {
    static CATEGORY: OnceLock<Vec<usize>> = OnceLock::new();
    static SKIN: OnceLock<Vec<usize>> = OnceLock::new();
    let category =
        CATEGORY.get_or_init(|| examples(&["😀", "👋", "🐱", "🍎", "🚗", "⚽", "💡", "⚠️", "🏁"]));
    let tone = SKIN.get_or_init(|| examples(&["👋", "👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿", "🫱🏻‍🫲🏿"]));
    filter_row(ui, "Category", &mut search.group, &GROUPS, category);
    if search.group == 0 || search.group == PEOPLE {
        filter_row(ui, "Skin tone", &mut search.tone, &TONES, tone);
    } else {
        search.tone = 0;
    }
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
            filters(ui, &mut search);
            ui.separator();
            let results = search.matches(lang);
            let reserved = if search.credits { 485. } else { 355. };
            let scroll = egui::ScrollArea::vertical()
                .id_salt((&search.query, search.group, search.tone))
                .max_height((ui.ctx().content_rect().height() - reserved).clamp(68., 226.));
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
                ui.toggle_value(&mut search.credits, "Twemoji · CC BY 4.0");
            });
            if search.credits {
                ui.horizontal_wrapped(|ui| {
                    ui.hyperlink_to(
                        "Twemoji © Twitter and contributors",
                        "https://github.com/jdecked/twemoji",
                    );
                    ui.hyperlink_to("CC BY 4.0", "https://creativecommons.org/licenses/by/4.0/");
                });
                egui::ScrollArea::vertical()
                    .id_salt("unicode-license")
                    .max_height(90.)
                    .show(ui, |ui| {
                        ui.label(include_str!("../assets/emoji/Unicode-LICENSE.txt"));
                    });
            }
            ui.data_mut(|data| data.insert_temp(id, search));
        });
    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_area_emoji_inline_filters_keep_the_picker_open_and_choose_a_result() {
        use egui::{Event, PointerButton, Pos2, Rect, vec2};
        let ctx = egui::Context::default();
        let current = std::cell::Cell::new(None);
        let run = |events, open| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680., 420.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(95.);
                        current.set(Some(picker(ui, current.get(), open)));
                    });
                },
            )
        };
        let visible = |text: &str| {
            let out = run(vec![], false);
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text==text))
        };
        let click = |symbol: &str, last: bool| {
            let idx = catalog().iter().position(|e| e.symbol == symbol).unwrap();
            let out = run(vec![], false);
            let id = ctx
                .data_mut(|data| {
                    data.get_temp::<egui::TextureHandle>(egui::Id::new(("area-emoji", idx)))
                })
                .unwrap()
                .id();
            let mut matches = out
                .shapes
                .iter()
                .filter(|s| s.shape.texture_id() == id)
                .map(|s| s.shape.visual_bounding_rect().center());
            let pos = if last {
                matches.next_back()
            } else {
                matches.next()
            }
            .unwrap_or_else(|| panic!("no visible icon {symbol}"));
            assert!(pos.x < 680. && pos.y < 420.);
            run(vec![Event::PointerMoved(pos)], false);
            for pressed in [true, false] {
                run(
                    vec![Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    false,
                );
            }
            run(vec![], false);
            idx
        };
        run(vec![], true);
        run(vec![], false);
        assert!(visible("Category") && visible("Skin tone"));
        click("👋", false);
        assert!(visible("People & Body"));
        click("👋🏽", false);
        assert!(egui::Popup::is_any_open(&ctx));
        assert!(visible("330 / 3944"));
        click("🐱", false);
        assert!(visible("160 / 3944"));
        assert!(!visible("Skin tone"));
        click("👋", false);
        click("👋🏽", false);
        let idx = click("👋🏽", true);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert_eq!(current.get(), Some(idx));
    }

    #[test]
    fn edit_area_emoji_all_languages_and_filters() {
        assert_eq!(catalog().len(), 3944);
        for lang in i18n::Language::ALL {
            assert_eq!(names(lang.id()).len(), catalog().len());
        }
        for (lang, query) in [
            ("en", "heart"),
            ("el", "καρδιά"),
            ("nl", "hart"),
            ("sv", "hjärta"),
            ("nb", "hjerte"),
            ("fi", "sydän"),
            ("en-GB", "heart"),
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
