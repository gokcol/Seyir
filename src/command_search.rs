//! Search the same localized actions and availability rules as the native menus.
use super::super::{
    panel_ui::{self, ActionButton, Glyph},
    region_effect::{self, Mode},
    view_tools::Tool as ViewTool,
};
use super::*;
use crate::i18n::tr;
use egui::{Key, Modifiers as Keys};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(Default)]
pub(in crate::viewer) struct Search {
    query: String,
    cursor: usize,
}

// Treat punctuation as a word boundary. Fold Latin accents for users typing
// on another keyboard, but preserve combining marks in scripts that need them.
fn search_text(value: &str) -> String {
    let mut latin = false;
    let mut text = String::with_capacity(value.len());
    for ch in value.nfd().flat_map(char::to_lowercase) {
        if is_combining_mark(ch) {
            if !latin {
                text.push(ch);
            }
        } else {
            latin = ch.is_ascii_alphabetic();
            if ch.is_alphanumeric() {
                text.push(ch);
            } else if !text.is_empty() && !text.ends_with(' ') {
                text.push(' ');
            }
        }
    }
    text.truncate(text.trim_end().len());
    text
}

impl Command {
    // These are real destinations in the parent command. Results always
    // name the command that will open, even for a nested slider.
    fn topics(self) -> &'static [&'static str] {
        use Command::*;
        match self {
            Shortcuts => &["Keyboard Shortcuts"],
            LightColor => &[
                "Filter",
                "Brightness",
                "Contrast",
                "Warmth",
                "Saturation",
                "Auto Enhance",
                "Auto Greyscale",
                "Vibrance",
                "Vignette",
                "Exposure",
                "Tint",
                "Shadows",
                "Highlights",
                "Levels",
                "Curves",
                "RGB histogram",
                "Equalize",
                "Channel Mixer",
                "Clarity",
                "Sharpness",
            ],
            Resize => &["By Dimensions", "By File Size", "By Percentage"],
            EditArea => &[
                "Edit Area",
                "Layers",
                "Add Layer",
                "Blend mode",
                "Layer opacity",
                "Range mask",
                "Select Area",
                "Add adjustment",
            ],
            Metadata => &[
                "EXIF",
                "IPTC",
                "XMP",
                "GPS",
                "Keywords",
                "Edit Metadata",
                "Remove Location",
                "Remove Personal Information",
                "Remove All Metadata",
                "Shift capture time",
            ],
            FolderBrowser => &["Browse", "Favourites", "Locations", "Cloud drives"],
            SaveProject | Open(OpenTarget::EditProject) => &[".seyir"],
            Tool(ViewTool::Split) => &["Before & After"],
            Area(Mode::Mono, _) => &["Greyscale", "B&W"],
            Area(Mode::Hsl, _) => &["HSL"],
            Area(Mode::Invert, _) => &["Invert"],
            Area(Mode::Transparent, _) => &["Transparency"],
            Area(Mode::RedEye, _) => &["Redeye"],
            Area(Mode::Noise, _) => &["Denoise"],
            _ => &[],
        }
    }

    fn glyph(self) -> Glyph {
        use Command::*;
        match self {
            Area(mode, _) => mode.tool().0,
            EditArea | PasteEdits | CopyEdits | Reedit | Tool(ViewTool::Adjustments) => {
                Glyph::Stack
            }
            LightColor => Glyph::Color,
            Crop | Perspective => Glyph::Crop,
            Resize | CopyResized => Glyph::Resize,
            Open(OpenTarget::Folder) | FolderBrowser | Tool(ViewTool::RevealEditable) => {
                Glyph::Folder
            }
            CreateCollage | OpenCollageProject | Open(OpenTarget::Project) | Recover => {
                Glyph::Collage
            }
            PasteImage => Glyph::Paste,
            Pick | AllPicks | PicksOnly | CopyPicks => Glyph::Picks,
            Compare | Flip(_) | Tool(ViewTool::Split) => Glyph::Swap,
            Tool(ViewTool::Picker) => Glyph::ReplaceColor,
            Tool(ViewTool::Grid) | Filmstrip => Glyph::Grid,
            Tool(ViewTool::Magnifier | ViewTool::Focus) | Zoom(_) | Actual => Glyph::Detail,
            Start | Animation | Tool(ViewTool::Review | ViewTool::Resume) => Glyph::Play,
            Pause | Stop => Glyph::Pause,
            Private => Glyph::Lock(true),
            Metadata | Properties | About | Tool(ViewTool::Overlay) => Glyph::Info,
            History | Recents => Glyph::List,
            Playback | Settings => Glyph::Settings,
            Shortcuts => Glyph::Keyboard,
            FeatureGuide => Glyph::Reveal,
            News => Glyph::Enhance,
            Updates => Glyph::Refresh,
            Save | SaveAs | SaveProject | Tool(ViewTool::SaveEditable | ViewTool::SaveLocal) => {
                Glyph::Save
            }
            Batch | QuickExport | Print => Glyph::Export,
            Undo | Revert | Manage(FileAction::Restore) => Glyph::Undo,
            Redo => Glyph::Redo,
            Back => Glyph::Previous,
            Forward => Glyph::Next,
            Rotate(_) => Glyph::TurnRight,
            Manage(FileAction::Trash) | Tool(ViewTool::DeleteEditable | ViewTool::DeleteLocal) => {
                Glyph::Trash
            }
            Manage(FileAction::Rename) => Glyph::Rename,
            Copy | CopySharing | Manage(_) | Tool(ViewTool::CopyPath) => Glyph::Copy,
            Filter => Glyph::Filter,
            _ => Glyph::Image,
        }
    }

    fn shortcut_hint(self, v: &Viewer, ctx: &egui::Context) -> String {
        use Command::*;
        if let Some(shortcut) = self.shortcut() {
            let key = match shortcut.key() {
                Code::KeyO => Key::O,
                Code::KeyC => Key::C,
                Code::KeyS => Key::S,
                Code::KeyV => Key::V,
                Code::KeyP => Key::P,
                Code::KeyY => Key::Y,
                Code::KeyZ => Key::Z,
                Code::Comma => Key::Comma,
                Code::F11 => Key::F11,
                Code::F1 => Key::F1,
                _ => return String::new(),
            };
            let mods = shortcut.modifiers();
            let mut keys = if mods.contains(CMD_OR_CTRL) {
                Keys::COMMAND
            } else {
                Keys::NONE
            };
            keys.shift = mods.contains(Modifiers::SHIFT);
            return ctx.format_shortcut(&egui::KeyboardShortcut::new(keys, key));
        }
        v.bindings
            .label(match self {
                Pick => "P",
                Compare => "C",
                Filmstrip => "T",
                ZoomLock => "Z",
                Tool(ViewTool::Grid) => "G",
                Tool(ViewTool::Picker) => "K",
                Tool(ViewTool::Focus) => "H",
                Tool(ViewTool::Overlay) => "I",
                Tool(ViewTool::Review) => "R",
                Tool(ViewTool::Magnifier) => "M",
                Actual => "1",
                Fit => "0",
                _ => "",
            })
            .to_owned()
    }
}

fn results(v: &Viewer, ctx: &egui::Context, query: &str) -> Vec<(Command, String)> {
    use Command::*;
    let mut commands = vec![
        EditArea,
        LightColor,
        Reedit,
        CopyEdits,
        PasteEdits,
        Crop,
        Perspective,
        History,
        Resize,
        Metadata,
        CreateCollage,
        Compare,
        Recents,
        OpenCollageProject,
        Batch,
        Filter,
        ShowAll,
        Pick,
        PicksOnly,
        AllPicks,
        CopyPicks,
        Back,
        Forward,
        QuickExport,
        PasteImage,
        Save,
        SaveAs,
        SaveProject,
        Print,
        Undo,
        Redo,
        Copy,
        CopySharing,
        CopyResized,
        Rotate(-90.),
        Rotate(90.),
        Flip(true),
        Flip(false),
        Revert,
        Fit,
        Actual,
        Zoom(1.25),
        Zoom(0.8),
        ZoomLock,
        Animation,
        Shortcuts,
        FeatureGuide,
        News,
        Updates,
        About,
        Filmstrip,
        FolderBrowser,
        Properties,
        Fullscreen,
        Start,
        Pause,
        Stop,
        Playback,
        Settings,
        Private,
        Recover,
    ];
    commands.extend(OpenTarget::ALL.map(Open));
    commands.extend(FileAction::ALL.map(Manage));
    commands.extend(
        super::super::view_tools::Tool::VIEW
            .into_iter()
            .chain(super::super::view_tools::Tool::FILE)
            .chain(super::super::view_tools::Tool::LOCAL)
            .map(Tool),
    );
    commands.extend(region_effect::TOOLS.map(|(mode, _, label)| Area(mode, label)));
    let normalized = search_text(query);
    if normalized.is_empty() && !query.trim().is_empty() {
        return Vec::new();
    }
    let query = normalized;
    let parts = query.split_whitespace().collect::<Vec<_>>();
    let mut list = Vec::new();
    for command in commands {
        if !command.enabled(v, ctx, false) {
            continue;
        }
        let title = command.label(v, ctx).replace("&&", "&");
        let alias = match command {
            Area(region_effect::Mode::Color, _) => crate::i18n::native("Selected Area"),
            Area(_, _) => crate::i18n::native("Adjust Image"),
            LightColor => crate::i18n::native("Full Image"),
            Open(_) => crate::i18n::native("Open"),
            Batch => crate::i18n::native("Contact sheet"),
            Tool(super::super::view_tools::Tool::Grid) => crate::i18n::native("Photo Stacks"),
            _ => "",
        };
        let display = if alias.is_empty() {
            title.clone()
        } else {
            format!("{title}   ·   {alias}")
        };
        if query.is_empty() {
            list.push((0, command, display));
            continue;
        }
        let mut key = search_text(&display);
        let matches = |key: &str| parts.iter().all(|part| key.contains(part));
        let rank = if key.starts_with(&query) { 0 } else { 1 };
        if matches(&key) {
            list.push((rank, command, display));
            continue;
        }
        if crate::i18n::current() != crate::i18n::Language::English {
            key.push(' ');
            key.push_str(&search_text(command.source_label(v, ctx)));
        }
        if matches(&key) {
            list.push((2, command, display));
            continue;
        }
        if let Some(&topic) = command.topics().iter().find(|topic| {
            let term = search_text(crate::i18n::native(topic));
            let english = search_text(topic);
            parts
                .iter()
                .all(|part| key.contains(part) || term.contains(part) || english.contains(part))
        }) {
            let route = match (command, topic) {
                (LightColor, "Levels" | "Curves" | "Equalize") => Some("RGB histogram"),
                (Resize, _) | (LightColor, "RGB histogram" | "Channel Mixer") => Some(topic),
                _ => None,
            };
            let line = route.map_or(display, |label| {
                format!("{title}   ·   {}", crate::i18n::native(label))
            });
            list.push((2, command, line));
        }
    }
    list.sort_by_key(|(rank, _, _)| *rank);
    list.into_iter()
        .map(|(_, command, label)| (command, label))
        .collect()
}

impl Viewer {
    pub(in crate::viewer) fn commands(&mut self, ctx: &egui::Context) {
        let Some(mut search) = self.tools.search.take() else {
            return;
        };
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Keys::NONE, key));
        let (up, down, enter) = (
            pressed(Key::ArrowUp),
            pressed(Key::ArrowDown),
            pressed(Key::Enter),
        );
        let mut run = None;
        let modal = egui::Modal::new("command-search".into())
            .frame(crate::theme::floating(ctx).inner_margin(14))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 64.).clamp(220., 440.));
                let field_changed = ui
                    .horizontal(|ui| {
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut search.query)
                                .desired_width(ui.available_width() - 44.)
                                .hint_text(tr("Find a command…")),
                        );
                        field.request_focus();
                        if field.changed() {
                            search.cursor = 0;
                        }
                        if panel_ui::close_button(ui).clicked() {
                            ui.close();
                        }
                        field.changed()
                    })
                    .inner;
                let hint = "Type a tool name such as Blur or Resize to open it directly. Use the arrow keys to move through the results and Enter to choose.";
                if search.query.is_empty() && ctx.content_rect().height() > 460. && self.picture.is_some() {
                    crate::i18n::paragraph(ui,hint,true);
                }
                ui.separator();
                let list_height = (ctx.content_rect().height() - ui.min_rect().height() - 74.).clamp(56., 340.);
                let matches = results(self, ctx, &search.query);
                if matches.is_empty() {
                    ui.weak(tr("No results"));
                    return;
                }
                let n = matches.len();
                search.cursor = search.cursor.min(n - 1);
                if up {
                    search.cursor = (search.cursor + n - 1) % n;
                }
                if down {
                    search.cursor = (search.cursor + 1) % n;
                }
                egui::ScrollArea::vertical()
                    .max_height(list_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (i, (command, label)) in matches.into_iter().enumerate() {
                            let active = i == search.cursor;
                            let label = crate::i18n::paint_command(&label);
                            let key = command.shortcut_hint(self,ctx);
                            let r = ui.add(ActionButton::row(command.glyph(), &label)
                                    .key(&key).quiet().active(active));
                            if active && (up || down || field_changed) {
                                r.scroll_to_me(None);
                            }
                            if r.clicked() || active && enter {
                                run = Some(command);
                            }
                        }
                    });
            });
        if modal.should_close() {
            return;
        }
        if let Some(cmd) = run {
            ctx.memory_mut(|m| m.stop_text_input());
            if cmd.available(self) && cmd.enabled(self, ctx, false) {
                cmd.run(self, ctx);
            }
        } else {
            self.tools.search = Some(search);
        }
    }
}

#[test]
fn keyboard_search_filters_unavailable_actions_and_dispatches_the_right_editor() {
    use super::super::{Decoded, load_texture};
    let ctx = egui::Context::default();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    assert!(results(&v, &ctx, "blur").is_empty());
    let decoded = Arc::new(Decoded {
        pixels: image::RgbaImage::new(60, 40),
        format: "PNG".into(),
    });
    v.picture = Some((decoded.clone(), load_texture(&ctx, "test", &decoded.pixels)));
    assert!(matches!(
        results(&v, &ctx, "Edit Area").first(),
        Some((Command::EditArea, name)) if name == "Adjust Image…"
    ));
    assert!(matches!(
        results(&v, &ctx, "Adjust Image").first(),
        Some((Command::EditArea, _))
    ));
    assert!(matches!(
        results(&v, &ctx, "Light Color Full Image").first(),
        Some((Command::LightColor, _))
    ));
    assert!(matches!(
        results(&v, &ctx, "Light Color Selected Area").first(),
        Some((Command::Area(region_effect::Mode::Color, _), _))
    ));
    let blurs = results(&v, &ctx, "BLUR");
    assert_eq!(blurs.len(), 2);
    assert!(matches!(
        blurs[0].0,
        Command::Area(region_effect::Mode::Blur, _)
    ));
    assert!(matches!(
        blurs[1].0,
        Command::Area(region_effect::Mode::Motion, _)
    ));
    let key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let frame = |v: &mut Viewer, events: Vec<egui::Event>| {
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                v.shortcuts(ctx);
                v.commands(ctx);
            },
        );
    };
    frame(&mut v, vec![key(Key::K, Keys::COMMAND)]);
    assert!(v.tools.search.is_some());
    frame(&mut v, vec![egui::Event::Text("blur".into())]);
    assert_eq!(v.tools.search.as_ref().unwrap().query, "blur");
    frame(&mut v, vec![key(Key::Enter, Keys::NONE)]);
    assert!(v.tools.search.is_none() && v.region_editor_open());
    assert!(v.crop.as_ref().unwrap().selection.pending_crop([60, 40]).0);
}

#[test]
fn nested_search_respects_context_and_accepts_localized_and_english_terms() {
    use super::super::{Decoded, load_texture};
    use crate::i18n::Language;
    let ctx = egui::Context::default();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    assert!(results(&v, &ctx, "Curves").is_empty());
    assert!(results(&v, &ctx, "?!").is_empty());
    assert!(!results(&v, &ctx, " ").is_empty());
    let image = Arc::new(Decoded {
        pixels: image::RgbaImage::new(30, 20),
        format: "PNG".into(),
    });
    v.picture = Some((image.clone(), load_texture(&ctx, "test", &image.pixels)));
    assert!(results(&v, &ctx, "EXIF").is_empty());
    assert!(
        matches!(results(&v,&ctx,"file size").first(), Some((Command::Resize,label)) if label.contains("By File Size"))
    );
    assert!(matches!(
        results(&v, &ctx, "red eye").first(),
        Some((Command::Area(Mode::RedEye, _), _))
    ));
    assert!(matches!(
        results(&v, &ctx, "blend mode").first(),
        Some((Command::EditArea, _))
    ));
    v.file = Some("test.png".into());
    assert!(matches!(
        results(&v, &ctx, "EXIF").first(),
        Some((Command::Metadata, _))
    ));
    for &language in Language::ALL {
        language.activate();
        for query in [crate::i18n::native("Feature Guide"), "feature guide"] {
            assert!(
                matches!(
                    results(&v, &ctx, query).first(),
                    Some((Command::FeatureGuide, _))
                ),
                "{language:?} {query}"
            );
        }
        for query in [crate::i18n::native("Curves"), "curves"] {
            assert!(
                results(&v, &ctx, query).iter().any(|(cmd, label)| matches!(
                    cmd,
                    Command::LightColor
                ) && label
                    .contains(crate::i18n::native("RGB histogram"))),
                "{language:?} {query}"
            );
        }
    }
    assert_eq!(search_text("Éditer – Réglages"), "editer reglages");
    assert_eq!(search_text("比 較"), "比 較");
    Language::English.activate();
}

#[test]
fn command_rows_show_the_bound_keys_and_metadata_opens_for_the_current_file() {
    let ctx = egui::Context::default();
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    let _ = ctx.run(Default::default(), |_| {});
    assert_eq!(Command::Pick.shortcut_hint(&v, &ctx), "P");
    assert!(matches!(
        results(&v, &ctx, "keyboard shortcuts").first(),
        Some((Command::Shortcuts, _))
    ));
    assert!(matches!(
        results(&v, &ctx, "What’s New").first(),
        Some((Command::News, _))
    ));
    assert!(matches!(
        results(&v, &ctx, v.updates.edition.check_label()).first(),
        Some((Command::Updates, _))
    ));
    assert_eq!(Command::Tool(ViewTool::Grid).shortcut_hint(&v, &ctx), "G");
    assert_eq!(
        Command::SaveAs.shortcut_hint(&v, &ctx),
        ctx.format_shortcut(&egui::KeyboardShortcut::new(
            Keys::COMMAND | Keys::SHIFT,
            Key::S
        ))
    );
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("original.png");
    let img = image::RgbaImage::new(30, 20);
    img.save(&path).unwrap();
    let data = std::fs::read(&path).unwrap();
    v.accept_paste(&ctx, img);
    v.file = Some(path.clone());
    let (cmd, _) = results(&v, &ctx, "remove location").remove(0);
    assert!(matches!(cmd, Command::Metadata));
    cmd.run(&mut v, &ctx);
    assert!(v.privacy.is_some());
    assert_eq!(std::fs::read(path).unwrap(), data);
}
