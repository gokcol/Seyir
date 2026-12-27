//! Drive the real editor and preview using the same controls as a person.
//! Only the input fixtures are written. Preview and Back must leave them alone.
use super::*;
use crate::{
    i18n::Language,
    metadata::{self, fields},
};
use egui::{Event, FullOutput, Modifiers, Pos2, Rect, Theme, accesskit::Role, vec2};
use form::View;
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

struct Editor {
    viewer: Viewer,
    ctx: egui::Context,
    screen: Rect,
}

impl Editor {
    fn open(paths: &[PathBuf], appearance: Theme) -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        Language::English.activate();
        ctx.set_theme(appearance);
        theme::apply(&ctx, viewer.layout);
        let info = (paths.len() == 1).then(|| metadata::read(&paths[0]).unwrap());
        viewer.open_privacy(&ctx, paths.to_vec(), info, Mode::Edit);
        Self {
            viewer,
            ctx,
            screen: Rect::from_min_size(Pos2::ZERO, vec2(860., 860.)),
        }
    }

    fn dialog(&self) -> &Dialog {
        self.viewer.privacy.as_deref().expect("editor closed")
    }

    fn frame(&mut self, events: Vec<Event>) -> FullOutput {
        self.ctx.run(
            egui::RawInput {
                screen_rect: Some(self.screen),
                events,
                ..Default::default()
            },
            |ctx| self.viewer.show_privacy(ctx),
        )
    }

    fn settled(&mut self) -> FullOutput {
        for _ in 0..3 {
            self.frame(vec![]);
        }
        self.frame(vec![])
    }

    fn press(&mut self, pos: Pos2) {
        assert!(self.screen.contains(pos));
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    fn click(&mut self, label: &str) {
        let out = self.settled();
        let pos = crate::crop::command_position(&out, label)
            .unwrap_or_else(|| text_rect(&out, label).center());
        self.press(pos);
    }

    fn type_in(&mut self, label: &str, value: &str) {
        let out = self.settled();
        let nodes = &out.platform_output.accesskit_update.unwrap().nodes;
        let field = nodes
            .iter()
            .find(|(_, n)| {
                n.role() == Role::TextInput
                    && nodes.iter().any(|(id, title)| {
                        n.labelled_by().contains(id)
                            && (title.label() == Some(label) || title.value() == Some(label))
                    })
            })
            .unwrap_or_else(|| panic!("missing input for {label}"))
            .1
            .bounds()
            .unwrap();
        self.press(egui::pos2(
            (field.x0 + field.x1) as f32 * 0.5,
            (field.y0 + field.y1) as f32 * 0.5,
        ));
        let select = |pressed| Event::Key {
            key: egui::Key::A,
            physical_key: None,
            modifiers: Modifiers::COMMAND,
            pressed,
            repeat: false,
        };
        self.frame(vec![
            select(true),
            select(false),
            Event::Text(value.to_owned()),
        ]);
    }

    fn preview(&mut self) -> FullOutput {
        self.click("Preview changes");
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.dialog().task.is_some() {
            assert!(Instant::now() < deadline);
            self.frame(vec![]);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(self.dialog().page == Page::Review);
        for row in &self.dialog().rows {
            row.result.as_ref().unwrap();
        }
        let out = self.settled();
        assert!(text_rect(&out, "Before").right() < text_rect(&out, "After").left());
        out
    }
}

fn text_rect(out: &FullOutput, label: &str) -> Rect {
    out.shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                let rect = Rect::from_min_size(t.pos, t.galley.size());
                assert!(
                    !t.galley.elided && s.clip_rect.expand(1.).contains_rect(rect),
                    "{label} clipped at {rect:?} in {:?}",
                    s.clip_rect
                );
                Some(rect)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {label}"))
}

fn photo(path: &Path, title: &str) -> Vec<u8> {
    image::RgbImage::new(20, 13).save(path).unwrap();
    let fields = [
        (Key::Title, title.to_owned()),
        (Key::Make, "Example Camera".into()),
        (Key::City, "London".into()),
    ]
    .into();
    privacy::preview(path, Change::Sync(fields).into(), None)
        .unwrap()
        .save(None)
        .unwrap();
    fs::read(path).unwrap()
}

#[test]
fn editing_in_all_three_views_preserves_inputs_through_review_and_back() {
    for appearance in [Theme::Light, Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        let bytes = photo(&path, "Old title");
        let mut ed = Editor::open(std::slice::from_ref(&path), appearance);
        assert!(ed.dialog().form.view == View::Simple);
        assert!(ed.dialog().form.edits().is_empty());
        text_rect(&ed.settled(), "Old title");
        ed.type_in("Title", "New title");
        ed.click("Basic");
        assert!(ed.dialog().form.view == View::Basic);
        text_rect(&ed.settled(), "New title");
        ed.type_in("Author / Photographer", "Alex");
        ed.click("Advanced");
        assert!(ed.dialog().form.view == View::Advanced);
        text_rect(&ed.settled(), "Example Camera");
        ed.type_in("ISO", "800");
        ed.click("Location");
        text_rect(&ed.settled(), "London");
        ed.click("Simple");
        let expected: fields::Values = [
            (Key::Title, "New title".into()),
            (Key::Author, "Alex".into()),
            (Key::Iso, "800".into()),
        ]
        .into();
        assert_eq!(ed.dialog().form.edits(), expected);
        let out = ed.preview();
        assert!(text_rect(&out, "Old title").right() < text_rect(&out, "New title").left());
        text_rect(&out, "800");
        ed.click("Back");
        assert!(ed.dialog().page == Page::Options);
        assert_eq!(ed.dialog().form.edits(), expected);
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn conflicting_titles_can_be_synced_cleared_and_reset_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("conflict.jpg");
    photo(&path, "Original caption");
    // The older editor writes only XMP, leaving the previous IPTC title in place.
    let info = metadata::read(&path).unwrap();
    let mut updated = info.editable.clone().unwrap();
    updated.title = "XMP caption".into();
    metadata::write(&path, &info, &updated).unwrap();
    let bytes = fs::read(&path).unwrap();
    let mut ed = Editor::open(std::slice::from_ref(&path), Theme::Light);
    assert_eq!(ed.dialog().form.draft[&Key::Title], "XMP caption");
    assert!(ed.dialog().form.edits().is_empty());
    ed.click("Clear field");
    assert_eq!(ed.dialog().form.edits()[&Key::Title], "");
    ed.click("Reset");
    assert!(ed.dialog().form.edits().is_empty());
    ed.click("Sync");
    assert_eq!(ed.dialog().form.edits()[&Key::Title], "XMP caption");
    let out = ed.preview();
    assert!(text_rect(&out, "Original caption").right() < text_rect(&out, "XMP caption").left());
    ed.click("Back");
    ed.click("Reset");
    assert!(ed.dialog().form.edits().is_empty());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn invalid_camera_values_block_preview_even_after_switching_views() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    let bytes = photo(&path, "Test");
    let mut ed = Editor::open(std::slice::from_ref(&path), Theme::Dark);
    ed.click("Advanced");
    for (label, invalid, valid) in [
        ("ISO", "65536", "200"),
        ("Exposure", "1/0", "1/250"),
        ("Aperture", "-1", "4"),
    ] {
        ed.type_in(label, invalid);
        ed.click("Simple");
        text_rect(&ed.settled(), &format!("{label} · {}", fields::INVALID));
        ed.click("Preview changes");
        assert!(ed.dialog().task.is_none() && ed.dialog().page == Page::Options);
        ed.click("Advanced");
        ed.type_in(label, valid);
        assert!(ed.dialog().change().validate().is_ok());
    }
    ed.preview();
    assert_eq!(ed.dialog().changed().count(), 1);
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn batch_preview_checks_only_selected_fields_across_views() {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["one.jpg", "two.png"].map(|file| dir.path().join(file));
    let originals = [photo(&paths[0], "First"), photo(&paths[1], "Second")];
    let mut ed = Editor::open(&paths, Theme::Light);
    ed.click("Title");
    ed.type_in("Title", "Ignore this draft");
    ed.click("Title");
    ed.click("Basic");
    ed.click("City");
    ed.type_in("City", "Paris");
    ed.click("Advanced");
    ed.click("ISO");
    ed.type_in("ISO", "320");
    ed.click("Simple");
    let form = &ed.dialog().form;
    assert_eq!(form.draft[&Key::Title], "Ignore this draft");
    assert_eq!(form.selected, [Key::City, Key::Iso].into());
    let first = ed.preview();
    assert_eq!(ed.dialog().changed().count(), 2);
    text_rect(&first, "First");
    ed.click("Next image");
    let second = ed.settled();
    text_rect(&second, "Second");
    for (i, out) in [first, second].iter().enumerate() {
        assert!(text_rect(out, "London").right() < text_rect(out, "Paris").left());
        text_rect(out, "320");
        assert_eq!(fs::read(&paths[i]).unwrap(), originals[i]);
    }
}

#[test]
fn all_metadata_tabs_and_actions_fit_the_minimum_viewer_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("small.jpg");
    photo(&path, "Original");
    for (appearance, touch) in [(Theme::Light, false), (Theme::Dark, true)] {
        let mut ed = Editor::open(std::slice::from_ref(&path), appearance);
        ed.screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
        ed.ctx
            .data_mut(|data| data.insert_temp("touch-ui".into(), touch));
        for &lang in Language::ALL {
            lang.activate();
            theme::install_ui_font(&ed.ctx, false);
            for view in [View::Simple, View::Basic, View::Advanced] {
                ed.viewer.privacy.as_mut().unwrap().form.view = view;
                let out = ed.settled();
                for label in ["Simple", "Basic", "Advanced", "Preview changes", "Cancel"] {
                    let rect = text_rect(&out, tr(label));
                    assert!(ed.screen.contains_rect(rect), "{lang:?} {label} {rect:?}");
                }
                if view == View::Advanced {
                    for label in ["Camera & lens", "Location", "Image", "Metadata"] {
                        assert!(
                            ed.screen.contains_rect(text_rect(&out, tr(label))),
                            "{lang:?}"
                        );
                    }
                }
            }
        }
        Language::English.activate();
    }
}

#[test]
fn empty_and_partial_gps_inputs_need_a_pair_and_advanced_can_fill_missing_tags() {
    let mut batch = form::Form::new(None);
    batch.selected.insert(Key::Latitude);
    assert!(!batch.ready());
    batch.selected.insert(Key::Longitude);
    assert!(batch.ready());
    batch.draft.insert(Key::Latitude, "42".into());
    assert!(!batch.ready());
    batch.draft.insert(Key::Longitude, "35".into());
    assert!(batch.ready());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("xmp-only.jpg");
    image::RgbImage::new(20, 13).save(&path).unwrap();
    let info = metadata::read(&path).unwrap();
    let mut fields = info.editable.clone().unwrap();
    fields.title = "Shared title".into();
    metadata::write(&path, &info, &fields).unwrap();
    let original = fs::read(&path).unwrap();
    let mut ed = Editor::open(std::slice::from_ref(&path), Theme::Dark);
    ed.click("Advanced");
    ed.click("Metadata");
    ed.click("Sync");
    assert_eq!(ed.dialog().form.edits()[&Key::Title], "Shared title");
    let out = ed.preview();
    text_rect(&out, "Title · EXIF · IPTC");
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn copy_and_paste_open_a_field_picker_and_only_stage_selected_values() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("source.jpg");
    let dst = dir.path().join("destination.jpg");
    let bytes = photo(&src, "Meeting");
    let other = photo(&dst, "Other");
    let mut ed = Editor::open(std::slice::from_ref(&src), Theme::Light);
    ed.click("Copy Metadata");
    ed.click("Copy");
    ed.click("Cancel");
    assert!(ed.viewer.privacy.is_none());
    ed.viewer.open_privacy(
        &ed.ctx,
        vec![dst.clone()],
        Some(metadata::read(&dst).unwrap()),
        Mode::Edit,
    );
    ed.click("Paste Metadata");
    ed.click("Select all");
    ed.click("Title");
    ed.click("Apply");
    let expected = fields::Values::from([(Key::Title, "Meeting".into())]);
    assert_eq!(ed.dialog().form.edits(), expected);
    let out = ed.preview();
    assert!(text_rect(&out, "Other").right() < text_rect(&out, "Meeting").left());
    assert_eq!(fs::read(src).unwrap(), bytes);
    assert_eq!(fs::read(dst).unwrap(), other);
}

#[test]
fn date_popup_preserves_time_and_cancels_without_changing_the_draft() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("source.jpg");
    photo(&src, "Test");
    for appearance in [Theme::Dark, Theme::Light] {
        let mut ed = Editor::open(std::slice::from_ref(&src), appearance);
        ed.type_in("Date taken", "2024-01-31 11:59:01");
        ed.click("Calendar");
        ed.click("Next month");
        ed.click("Apply");
        assert_eq!(ed.dialog().form.edits()[&Key::Taken], "2024-02-29 11:59:01");
        ed.click("Calendar");
        ed.click("Next month");
        ed.click("18");
        ed.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(ed.dialog().page == Page::Options);
        assert_eq!(ed.dialog().form.edits()[&Key::Taken], "2024-02-29 11:59:01");
        let out = ed.preview();
        text_rect(&out, "2024-02-29 11:59:01");
    }
}

#[test]
fn popup_actions_fit_the_minimum_window_in_each_language() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("source.jpg");
    photo(&src, "Summer");
    for (appearance, touch) in [(Theme::Light, false), (Theme::Dark, true)] {
        for (open, actions) in [
            ("Calendar", &["Next month", "Previous month", "Apply"][..]),
            ("Copy Metadata", &["Copy"][..]),
        ] {
            let mut ed = Editor::open(std::slice::from_ref(&src), appearance);
            ed.click(open);
            ed.screen = Rect::from_min_size(Pos2::ZERO, vec2(680., 420.));
            ed.ctx
                .data_mut(|data| data.insert_temp("touch-ui".into(), touch));
            for &lang in Language::ALL {
                lang.activate();
                theme::install_ui_font(&ed.ctx, false);
                let out = ed.settled();
                for &label in actions {
                    let p = crate::crop::command_position(&out, tr(label))
                        .unwrap_or_else(|| panic!("{lang:?} missing {label}"));
                    assert!(ed.screen.contains(p), "{lang:?} {label} {p:?}");
                }
            }
            Language::English.activate();
        }
    }
}

#[test]
fn blank_batch_add_is_harmless_and_fill_only_skips_existing_fields() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.jpg");
    let second = dir.path().join("second.png");
    let bytes = photo(&first, "Original");
    image::RgbImage::new(16, 18).save(&second).unwrap();
    let mut ed = Editor::open(&[first.clone(), second], Theme::Dark);
    ed.click("Keywords (comma separated)");
    ed.click("Add");
    assert!(ed.dialog().form.edits().is_empty());
    ed.click("Fill missing fields only");
    ed.click("Title");
    ed.type_in("Title", "New");
    ed.preview();
    assert_eq!(ed.dialog().changed().count(), 1);
    assert_eq!(ed.dialog().photo, 1);
    assert_eq!(fs::read(first).unwrap(), bytes);
}

#[test]
fn private_editing_hides_metadata_reuse_tools() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("source.jpg");
    photo(&src, "Sample");
    let mut ed = Editor::open(std::slice::from_ref(&src), Theme::Light);
    ed.click("Cancel");
    ed.viewer.browse.private = true;
    ed.viewer.open_privacy(
        &ed.ctx,
        vec![src.clone()],
        Some(metadata::read(&src).unwrap()),
        Mode::Edit,
    );
    let out = ed.settled();
    for label in ["Copy Metadata", "Paste Metadata", "My templates"] {
        assert!(crate::crop::command_position(&out, label).is_none());
    }
    assert!(crate::crop::command_position(&out, "Calendar").is_some());
}
