//! Search the same localized actions and availability rules as the native menus.
use super::super::{panel_ui, region_effect};
use super::*;
use crate::i18n::tr;
use egui::{Key, Modifiers as Keys};

#[derive(Default)]
pub(in crate::viewer) struct Search {
    query: String,
    cursor: usize,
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
    let query = query.trim().to_lowercase();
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
        // Old command names remain searchable without cluttering the new labels.
        let legacy = match command {
            EditArea => crate::i18n::native("Edit Area"),
            LightColor => crate::i18n::native("Filter"),
            _ => "",
        };
        let mut key = display.to_lowercase();
        if !legacy.is_empty() {
            key.push(' ');
            key.push_str(&legacy.to_lowercase());
        }
        if query.split_whitespace().all(|part| key.contains(part)) {
            list.push((command, display));
        }
    }
    list.sort_by_key(|(_, text)| !text.to_lowercase().starts_with(&query));
    list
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
                ui.separator();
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
                    .max_height((ctx.content_rect().height() - 140.).clamp(92., 330.))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (i, (command, label)) in matches.into_iter().enumerate() {
                            let active = i == search.cursor;
                            let label = crate::i18n::paint_command(&label);
                            let r = ui.add_sized(
                                [ui.available_width(), 30.],
                                egui::Button::selectable(active, label).truncate(),
                            );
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
