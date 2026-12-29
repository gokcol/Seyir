//! Check actual buttons, including icon-only controls, at the minimum viewer size.
//! Each case renders in isolation so a button in another window cannot satisfy it.
use super::*;
use crate::i18n::Language;
use egui::{Context, Pos2, Rect, accesskit::Role, vec2};
use files::FileAction;

impl Case {
    fn close_label(&self) -> &'static str {
        match self.exit {
            "Close window" | "End Compare" | "Hide folder browser" => self.exit,
            _ => "Close",
        }
    }
}

struct Case {
    name: &'static str,
    exit: &'static str,
    actions: &'static [&'static str],
    open: fn(&mut Viewer, &Context),
    draw: fn(&mut Viewer, &Context),
}

fn paths(v: &Viewer) -> Vec<PathBuf> {
    v.entries.iter().map(|entry| entry.path.clone()).collect()
}

fn cases() -> Vec<Case> {
    let case = |name,
                exit,
                actions: &'static [&'static str],
                open: fn(&mut Viewer, &Context),
                draw: fn(&mut Viewer, &Context)| {
        Case {
            name,
            exit,
            actions,
            open,
            draw,
        }
    };
    let about = |v: &mut Viewer, ctx: &Context| {
        v.show_about(ctx, v.about.unwrap());
    };
    vec![
        case(
            "Perspective",
            "Cancel",
            &["Reset", "Apply"],
            Viewer::start_perspective,
            Viewer::show_perspective,
        ),
        case(
            "Edit History",
            "Close",
            &[],
            Viewer::open_history,
            Viewer::show_history,
        ),
        case(
            "Quick Grid",
            "Close",
            &[],
            |v, _| v.toggle_grid(),
            Viewer::grid_frame,
        ),
        case(
            "Export preview",
            "Close",
            &[],
            |v, ctx| {
                v.open_export(ExportKind::SaveAs);
                let e = v.export.as_mut().unwrap();
                e.proof = Some(sharing::Proof::photo(
                    ctx,
                    &e.image,
                    e.size,
                    e.sharing,
                    e.ext,
                    e.destination.path.clone(),
                ));
            },
            Viewer::export_options,
        ),
        case(
            "Delete saved edit",
            "Cancel",
            &["Delete Saved Version"],
            |v, _| v.prepare_delete_dialog(),
            Viewer::show_delete_saved_edit,
        ),
        case(
            "Paste edits",
            "Cancel",
            &["Apply"],
            |v, ctx| {
                v.canvas.rotate_by(90.);
                v.copy_edits();
                v.canvas.rotate_by(-90.);
                v.paste_edits(ctx);
            },
            Viewer::show_paste_edits,
        ),
        case(
            "Image changed on disk",
            "Keep editing",
            &["Reload"],
            |v, _| v.external.incoming = Some(Loaded::new(v.original.clone().unwrap(), 512)),
            Viewer::external_prompt,
        ),
        case(
            "Save metadata on exit",
            "Cancel",
            &["Save metadata", "Discard"],
            |v, _| {
                let info = metadata::read(v.file.as_ref().unwrap()).unwrap();
                let mut draft = info.editable.clone().unwrap_or_default();
                draft.title = String::from("Updated");
                v.info.loaded = Some(info);
                v.info.draft = Some(draft);
                v.pending_leave = Some(Destination::Close);
            },
            Viewer::unsaved_prompt,
        ),
        case(
            "Batch filters",
            "Cancel",
            &["Choose destination folder"],
            |v, _| v.filter_photos(paths(v)),
            Viewer::show_batch,
        ),
        case(
            "Pending collage",
            "Keep editing",
            &[collage::SAVE_PROJECT, "Discard"],
            |v, ctx| v.collage_from(ctx, paths(v)),
            |v, ctx| {
                v.confirm_preview_exit(ctx, "Create Collage", true, true);
            },
        ),
        case(
            "Settings",
            "Done",
            &["About Seyir"],
            |v, _| v.settings_open = true,
            Viewer::settings,
        ),
        case(
            "Playback",
            "Done",
            &["About Seyir"],
            |v, _| {
                v.settings_open = true;
                v.settings_tab = SettingsTab::Playback;
            },
            Viewer::settings,
        ),
        case(
            "About",
            "Close",
            &[],
            |v, _| v.about = Some(about::Page::Overview),
            about,
        ),
        case(
            "What’s new",
            "Close",
            &["Back"],
            |v, _| v.about = Some(about::Page::News),
            about,
        ),
        #[cfg(not(mac_app_store))]
        case(
            "Updates",
            "Close",
            &["Back"],
            |v, _| v.about = Some(about::Page::Updates),
            about,
        ),
        case(
            "Shortcuts",
            "Close",
            &[],
            |v, _| v.shortcuts_open = true,
            Viewer::show_shortcuts,
        ),
        case(
            "Commands",
            "Close",
            &[],
            |v, _| v.tools.search = Some(Default::default()),
            Viewer::commands,
        ),
        case(
            "Recent images",
            "Close",
            &[],
            |v, _| {
                v.tools.recents = true;
                v.browse.private = false;
                v.recents = Default::default();
            },
            Viewer::visual_recents,
        ),
        case(
            "Folder tools",
            "Close",
            &[],
            |v, _| v.organizer = Some(Default::default()),
            Viewer::show_organizer,
        ),
        case(
            "Folder search",
            "Cancel",
            &[],
            |v, _| v.start_folder_find(),
            Viewer::show_folder_find,
        ),
        case(
            "Filter",
            "Cancel",
            &["Apply"],
            |v, _| v.start_filter(),
            Viewer::show_filter,
        ),
        case(
            "Go to image",
            "Cancel",
            &["Go to image"],
            |v, _| v.tools.number = Some("2".into()),
            Viewer::jump_number,
        ),
        case(
            "Collections",
            "Close",
            &["+"],
            |v, _| v.browse.sets.open = true,
            Viewer::show_collections,
        ),
        case(
            "Thumbnail properties",
            "Close",
            &[],
            |v, _| {
                let path = v.file.clone().unwrap();
                let info = metadata::read(&path).unwrap();
                v.tools.inspection =
                    Some(thumbnail_menu::Inspection::Properties(path, Box::new(info)));
            },
            Viewer::show_inspection,
        ),
        case(
            "Quick Look",
            "Close",
            &[],
            |v, ctx| {
                v.tools.inspection = Some(thumbnail_menu::Inspection::Look(
                    v.file.clone().unwrap(),
                    preview::Preview::new(ctx),
                ))
            },
            Viewer::show_inspection,
        ),
        case(
            "Compare",
            "End Compare",
            &[],
            |v, ctx| v.tools.board = Some(compare_grid::Board::new(ctx, paths(v))),
            Viewer::compare_board,
        ),
        case(
            "Rename",
            "Cancel",
            &["Rename"],
            |v, ctx| v.manage_file(ctx, FileAction::Rename),
            Viewer::show_file_controls,
        ),
        case(
            "Group rename",
            "Cancel",
            &["Rename…"],
            |v, _| v.manage_selection(FileAction::Rename, paths(v)),
            Viewer::show_file_controls,
        ),
        case(
            "Trash group",
            "Cancel",
            &["Move to Trash"],
            |v, _| v.manage_selection(FileAction::Trash, paths(v)),
            Viewer::show_file_controls,
        ),
        case(
            "Transfer",
            "Cancel",
            &["Browse for folder…"],
            |v, _| {
                v.manage_selection(
                    FileAction::Transfer(crate::file_ops::Transfer::Copy),
                    paths(v),
                )
            },
            Viewer::show_file_controls,
        ),
        case(
            "File error",
            "Close",
            &[],
            |v, _| v.finish_file_operation(Err("Sample error".into())),
            Viewer::show_file_controls,
        ),
        case(
            "Revert",
            "Cancel",
            &["Reset"],
            |v, _| v.tools.reset = true,
            Viewer::show_tool_dialog,
        ),
        case(
            "Replace original",
            "Cancel",
            &["Replace Original"],
            |v, _| {
                v.canvas.rotate_by(90.);
                v.confirm_save_image()
            },
            Viewer::save_original_prompt,
        ),
        case(
            "Unsaved changes",
            "Cancel",
            &["Save", "Discard"],
            |v, _| {
                v.canvas.rotate_by(90.);
                v.pending_leave = Some(Destination::Close)
            },
            Viewer::unsaved_prompt,
        ),
        case(
            "Pending preview",
            "Keep editing",
            &["Apply", "Discard"],
            |_, _| {},
            |v, ctx| {
                v.confirm_preview_exit(ctx, "Crop", true, true);
            },
        ),
        case(
            "Crop",
            "Cancel",
            &["Apply Crop"],
            Viewer::start_crop,
            Viewer::show_crop,
        ),
        case(
            "Crop inside Edit Area",
            "Cancel",
            &["Apply Crop", "Reset"],
            |v, ctx| {
                v.start_region_effect(ctx, region_effect::Mode::Blur);
                v.crop.as_mut().unwrap().selection.open_trim_for_test();
            },
            |v, ctx| v.crop.as_mut().unwrap().selection.show_trim_for_test(ctx),
        ),
        case(
            "Edit Area",
            "Cancel",
            &["Apply"],
            |v, ctx| v.start_region_effect(ctx, region_effect::Mode::Select),
            Viewer::show_crop,
        ),
        case(
            "Edit Area with blur",
            "Cancel",
            &["Apply"],
            |v, ctx| v.start_region_effect(ctx, region_effect::Mode::Blur),
            Viewer::show_crop,
        ),
        case(
            "Light & Color",
            "Cancel",
            &["Apply"],
            Viewer::start_light_color,
            Viewer::show_crop,
        ),
        case(
            "Resize",
            "Cancel",
            &["Apply Resize"],
            |v, _| v.open_export(ExportKind::Resize),
            Viewer::export_options,
        ),
        case(
            "Copy resized",
            "Cancel",
            &["Copy"],
            |v, _| v.open_export(ExportKind::Copy),
            Viewer::export_options,
        ),
        case(
            "Save as",
            "Cancel",
            &["Choose File…"],
            |v, _| v.open_export(ExportKind::SaveAs),
            Viewer::export_options,
        ),
        case(
            "Batch",
            "Cancel",
            &["Choose destination folder"],
            |v, _| v.batch_from(paths(v), true),
            Viewer::show_batch,
        ),
        case(
            "Batch complete",
            "Close",
            &["Open export folder"],
            |v, _| {
                v.batch_from(paths(v), true);
                v.batch
                    .as_mut()
                    .unwrap()
                    .prepare_result_for_test(v.folder.as_deref().unwrap());
            },
            Viewer::show_batch,
        ),
        case(
            "Remove location",
            "Cancel",
            &["Preview changes"],
            |v, ctx| v.open_privacy(ctx, paths(v), None, privacy_panel::Mode::Location),
            Viewer::show_privacy,
        ),
        case(
            "Remove personal information",
            "Cancel",
            &["Preview changes"],
            |v, ctx| v.open_privacy(ctx, paths(v), None, privacy_panel::Mode::Personal),
            Viewer::show_privacy,
        ),
        case(
            "Remove all metadata",
            "Cancel",
            &["Preview changes"],
            |v, ctx| v.open_privacy(ctx, paths(v), None, privacy_panel::Mode::All),
            Viewer::show_privacy,
        ),
        case(
            "Metadata",
            "Cancel",
            &["Preview changes"],
            |v, ctx| v.open_privacy(ctx, paths(v), None, privacy_panel::Mode::Edit),
            Viewer::show_privacy,
        ),
        case(
            "Collage",
            "Close",
            &[collage::SAVE_PROJECT, "Save As…"],
            |v, ctx| v.collage_from(ctx, paths(v)),
            Viewer::show_collage,
        ),
        case(
            "Folder browser",
            "Hide folder browser",
            &[],
            |v, _| v.browser = true,
            |v, ctx| v.floating_folder(ctx, ctx.content_rect()),
        ),
        case(
            "Properties",
            "Close window",
            &[],
            |v, _| v.info.visible = true,
            |v, ctx| v.floating_panels(ctx, ctx.content_rect(), Layout::FloatingControls),
        ),
    ]
}

fn fixture(ctx: &Context, files: &[PathBuf], source: &Arc<Decoded>) -> Viewer {
    let mut v = Viewer::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        Default::default(),
    );
    v.folder = Some(files[0].parent().unwrap().into());
    v.entries = files.iter().cloned().map(Entry::selected).collect();
    v.file = Some(files[0].clone());
    v.picture = Some((source.clone(), load_texture(ctx, "sample", &source.pixels)));
    v.original = Some(source.clone());
    v.browser = false;
    v.extras.appearance.smooth = false;
    v
}

#[test]
fn dialogs_keep_a_visible_exit_and_their_commit_actions() {
    let temp = tempfile::tempdir().unwrap();
    let source = Arc::new(Decoded {
        pixels: RgbaImage::new(90, 60),
        format: "PNG".into(),
    });
    let files = ["first.png", "second.png", "third.png"].map(|n| temp.path().join(n));
    for path in &files {
        source.pixels.save(path).unwrap();
    }
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
    let mut failures = Vec::new();
    for case in cases() {
        for (dark, touch) in [(false, false), (true, false), (false, true), (true, true)] {
            let ctx = Context::default();
            ctx.data_mut(|d| d.insert_temp("touch-ui".into(), touch));
            ctx.enable_accesskit();
            let mut v = fixture(&ctx, &files, &source);
            ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            crate::theme::apply(&ctx, v.layout);
            (case.open)(&mut v, &ctx);
            for &lang in Language::ALL {
                lang.activate();
                crate::theme::install_ui_font(&ctx, false);
                let mut draw = || {
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| (case.draw)(&mut v, ctx),
                    )
                };
                for _ in 0..3 {
                    draw();
                }
                let out = draw();
                let tree = out.platform_output.accesskit_update.unwrap();
                let buttons = tree
                    .nodes
                    .iter()
                    .filter(|(_, n)| n.role() == Role::Button)
                    .map(|(_, n)| (n.label().unwrap_or_default(), n.bounds(), n.is_disabled()))
                    .collect::<Vec<_>>();
                let close = case.close_label();
                // Check both controls independently. A labelled footer cannot
                // stand in for the compact header button (or vice versa).
                let needs_footer = matches!(
                    case.name,
                    "About"
                        | "What’s new"
                        | "Updates"
                        | "Shortcuts"
                        | "Folder tools"
                        | "Thumbnail properties"
                        | "Quick Look"
                        | "Recent images"
                        | "Export preview"
                        | "Batch complete"
                        | "Collections"
                        | "File error"
                );
                let checks = std::iter::once((close, true))
                    .chain(std::iter::once((case.exit, false)))
                    .chain(case.actions.iter().map(|&a| (a, false)));
                for (key, icon) in checks {
                    let expected = match key {
                        "Close window" | "+" => key,
                        key => tr(key),
                    };
                    let found = buttons.iter().any(|&(label, b, disabled)| {
                        label == expected
                            && (!(icon || key == case.exit) || !disabled)
                            && b.is_some_and(|r| {
                                if icon && r.width() > 44. {
                                    return false;
                                }
                                if !icon && needs_footer && key == "Close" && r.width() <= 44. {
                                    return false;
                                }
                                r.width() > 0.
                                    && r.height() > 0.
                                    && r.x0 >= 0.
                                    && r.y0 >= 0.
                                    && r.x1 <= f64::from(screen.right())
                                    && r.y1 <= f64::from(screen.bottom())
                            })
                    });
                    if !found {
                        failures.push(format!(
                            "{} {lang:?} dark={dark} touch={touch} expected {key} icon={icon}, found {:?}",
                            case.name,
                            buttons.iter().filter(|b| b.0 == expected).collect::<Vec<_>>()
                        ));
                    }
                }
            }
            Language::English.activate();
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn mouse_touch_and_escape_only_dismiss_the_active_dialog() {
    use crate::canvas::touch_events::primary_touch;
    use egui::{Event, Key, Modifiers, PointerButton};
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Input {
        Mouse,
        Touch,
        #[cfg(target_os = "macos")]
        Display,
        Escape,
    }
    let temp = tempfile::tempdir().unwrap();
    let source = Arc::new(Decoded {
        pixels: RgbaImage::new(90, 60),
        format: "PNG".into(),
    });
    let files = ["first.png", "second.png", "third.png"].map(|n| temp.path().join(n));
    for file in &files {
        source.pixels.save(file).unwrap();
    }
    let original = std::fs::read(&files[0]).unwrap();
    let mut failed = vec![];
    for case in cases() {
        for method in [
            Input::Mouse,
            Input::Touch,
            #[cfg(target_os = "macos")]
            Input::Display,
            Input::Escape,
        ] {
            let esc = method == Input::Escape;
            // A persistent sidebar is not a modal and does not own Escape.
            if esc && matches!(case.name, "Folder browser" | "Properties" | "Quick Grid") {
                continue;
            }
            let ctx = Context::default();
            ctx.enable_accesskit();
            let mut v = fixture(&ctx, &files, &source);
            (case.open)(&mut v, &ctx);
            let frame = |v: &mut Viewer, events| {
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680., 420.))),
                    events,
                    ..Default::default()
                };
                eframe::App::raw_input_hook(v, &ctx, &mut input);
                ctx.run(input, |ctx| {
                    crate::theme::input_style(ctx, false);
                    (case.draw)(v, ctx);
                })
            };
            // Collage previews are asynchronous. Wait for the final layout
            // before measuring the close button and sending pointer events.
            if case.name == "Collage" {
                let started = Instant::now();
                while v.collage.as_ref().is_some_and(collage::Editor::busy) {
                    frame(&mut v, vec![]);
                    assert!(started.elapsed() < Duration::from_secs(15));
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            for _ in 0..3 {
                frame(&mut v, vec![]);
            }
            if esc {
                let escape = |v: &mut Viewer| {
                    let keys = [true, false].map(|pressed| Event::Key {
                        key: Key::Escape,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    });
                    frame(v, keys.into());
                };
                escape(&mut v);
                if case.name == "Edit Area with blur" {
                    // The settings palette is the active control on the first Esc.
                    assert!(v.region_editor_open() && !v.confirming_preview());
                    escape(&mut v);
                }
            } else {
                // Read the real hit target only after it has stayed put
                // through a complete frame, including asynchronous relayouts.
                let position = |out: egui::FullOutput| {
                    out.platform_output
                        .accesskit_update
                        .unwrap()
                        .nodes
                        .into_iter()
                        .find_map(|(_, n)| {
                            (n.role() == Role::Button
                                && n.label() == Some(case.close_label())
                                && !n.is_disabled())
                            .then(|| n.bounds())
                            .flatten()
                            .filter(|r| r.width() <= 44.)
                        })
                };
                let mut previous = position(frame(&mut v, vec![]));
                let bounds = (0..24)
                    .find_map(|_| {
                        let current = position(frame(&mut v, vec![]));
                        let stable = previous == current;
                        previous = current;
                        current.filter(|_| stable)
                    })
                    .unwrap_or_else(|| panic!("{} missing or unstable close icon", case.name));
                let pos = egui::pos2(
                    (bounds.x0 + bounds.x1) as f32 / 2.,
                    (bounds.y0 + bounds.y1) as f32 / 2.,
                );
                if method == Input::Touch {
                    use egui::TouchPhase::*;
                    let end = pos + vec2(7., 2.);
                    frame(&mut v, primary_touch(Start, pos));
                    frame(&mut v, primary_touch(Move, end));
                    frame(&mut v, primary_touch(End, end));
                } else if method == Input::Mouse {
                    frame(&mut v, vec![Event::PointerMoved(pos)]);
                    for pressed in [true, false] {
                        frame(
                            &mut v,
                            vec![Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            }],
                        );
                    }
                }
                #[cfg(target_os = "macos")]
                if method == Input::Display {
                    // Contact and lift can both arrive before the next redraw.
                    v.touch_input
                        .queue_mac_contact(1, egui::TouchPhase::Start, pos);
                    v.touch_input
                        .queue_mac_contact(1, egui::TouchPhase::End, pos);
                    frame(&mut v, vec![]);
                    frame(&mut v, vec![]);
                }
            }
            let dismissed = match case.name {
                "Folder browser" => !v.browser,
                "Properties" => !v.info.visible,
                "Quick Grid" => v.tools.grid.is_none(),
                "Crop inside Edit Area" => {
                    v.crop.as_ref().is_some_and(|c| !c.selection.is_trimming())
                }
                "Export preview" => v.export.as_ref().is_some_and(|e| e.proof.is_none()),
                "Pending collage" => !v.confirming_preview() && v.collage.is_some(),
                "Pending preview" => !v.confirming_preview(),
                "Edit Area with blur" => v.confirming_preview() && v.region_editor_open(),
                "Collage" => v.confirming_preview() || !v.image_dialog_open(),
                _ => !v.image_dialog_open() && !v.settings_open,
            };
            if !dismissed || v.closing || v.saving_image || v.info.saving || v.picker.is_some() {
                failed.push((case.name, method));
            }
            assert!(
                files
                    .iter()
                    .all(|file| std::fs::read(file).unwrap() == original)
            );
        }
    }
    assert!(failed.is_empty(), "Failed (dialog, input) {failed:?}");
}
