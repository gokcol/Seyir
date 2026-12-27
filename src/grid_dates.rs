//! Date destinations in displayed order. Store aggregate counts and jump
//! targets, not paths. Rebuild alongside the grid only when its contents change.
use super::{ActionButton, Entry, Glyph, egui, tr};
use chrono::Datelike;

#[derive(Clone, Copy)]
struct Span {
    first: usize,
    count: usize,
}

struct Year {
    number: i32,
    span: Span,
    months: Vec<(u32, Span)>,
}

#[derive(Default)]
pub(super) struct Dates {
    years: Vec<Year>,
    missing: Option<Span>,
    online: Option<Span>,
    expanded: Option<i32>,
}

#[derive(Clone, Copy)]
pub(super) struct Jump {
    pub first: usize,
    pub select: usize,
}

impl Span {
    fn jump(self) -> Jump {
        Jump {
            first: self.first,
            select: 0,
        }
    }

    fn row(&self, ui: &mut egui::Ui, icon: Glyph, label: &str) -> bool {
        ui.add(ActionButton::row(icon, label).key(&self.count.to_string()))
            .clicked()
    }
}

impl Dates {
    pub(super) fn undated_selection(&self, selection: &crate::gallery::Selection) -> bool {
        let Some(span) = self.missing else {
            return false;
        };
        // Indices are sorted and undated entries always form one contiguous
        // range. Checking its endpoints is sufficient, even for huge selections.
        selection.indices.first().is_some_and(|&i| i >= span.first)
            && selection
                .indices
                .last()
                .is_some_and(|&i| i < span.first + span.count)
    }

    pub(super) fn submenu(&mut self, ui: &mut egui::Ui) -> Option<Jump> {
        use egui::containers::menu::{MenuConfig, SubMenuButton};
        let mut jump = None;
        SubMenuButton::new(tr("Jump to date"))
            .config(MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside))
            .ui(ui, |ui| jump = self.list(ui));
        jump
    }

    pub(super) fn record(&mut self, entry: &Entry, first: usize, count: usize) {
        let start = Span { first, count: 0 };
        // Cloud placeholders have unknown metadata. They are never included
        // in an undated selection, or opened to populate this navigator.
        if entry.online_only {
            self.online.get_or_insert(start).count += count;
            return;
        }
        let Some(time) = entry.taken else {
            self.missing.get_or_insert(start).count += count;
            return;
        };
        if self.years.last().is_none_or(|y| y.number != time.year()) {
            self.years.push(Year {
                number: time.year(),
                span: start,
                months: Vec::new(),
            });
        }
        let year = self.years.last_mut().unwrap();
        year.span.count += count;
        if year.months.last().is_none_or(|(m, _)| *m != time.month()) {
            year.months.push((time.month(), start));
        }
        year.months.last_mut().unwrap().1.count += count;
    }

    pub(super) fn popup(&mut self, first: usize, button: &egui::Response) -> Option<Jump> {
        if button.clicked() {
            self.expanded = self
                .years
                .iter()
                .rev()
                .find(|y| y.span.first <= first)
                .map(|y| y.number);
        }
        let mut jump = None;
        egui::Popup::menu(button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(crate::theme::floating(&button.ctx).inner_margin(9))
            .show(|ui| {
                ui.set_width(285.);
                ui.strong(tr("Jump to date"));
                jump = self.list(ui);
            });
        jump
    }

    fn list(&mut self, ui: &mut egui::Ui) -> Option<Jump> {
        let mut jump = None;
        ui.set_min_width(270.);
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 125.).clamp(135., 330.))
            .show(ui, |ui| {
                if let Some(span) = self.missing {
                    ui.horizontal(|ui| {
                        let select = ActionButton::new(Glyph::Check, "Select");
                        let select = select.compact(select.width(ui) > 89.);
                        let width =
                            ui.available_width() - select.width(ui) - ui.spacing().item_spacing.x;
                        ui.allocate_ui(egui::vec2(width, 0.), |ui| {
                            if span.row(ui, Glyph::Image, tr("Missing capture date")) {
                                jump = Some(span.jump());
                            }
                        });
                        if ui.add(select).on_hover_text(tr("Select all")).clicked() {
                            // Undated photographs never form stacks, so this
                            // range contains exactly the visible local files.
                            jump = Some(Jump {
                                first: span.first,
                                select: span.count,
                            });
                        }
                    });
                }
                if let Some(span) = self.online
                    && span.row(ui, Glyph::Cloud, tr("Online only"))
                {
                    jump = Some(span.jump());
                }
                if (self.online.is_some() || self.missing.is_some()) && !self.years.is_empty() {
                    ui.separator();
                }
                for year in &self.years {
                    let open = self.expanded == Some(year.number);
                    ui.horizontal(|ui| {
                        let icon = if open { Glyph::Down } else { Glyph::Chevron };
                        if ui
                            .add(ActionButton::new(icon, "Month").compact(true))
                            .clicked()
                        {
                            self.expanded = (!open).then_some(year.number);
                        }
                        if year.span.row(ui, Glyph::Grid, &year.number.to_string()) {
                            jump = Some(year.span.jump());
                        }
                    });
                    if open {
                        ui.indent(year.number, |ui| {
                            for (month, span) in &year.months {
                                let date = format!("{}-{month:02}", year.number);
                                if span.row(ui, Glyph::Image, &date) {
                                    jump = Some(span.jump());
                                }
                            }
                        });
                    }
                }
            });
        if jump.is_some() {
            ui.close();
        }
        jump
    }
}

#[test]
fn counts_match_large_filtered_grids_with_stacks_and_online_placeholders() {
    let dates = [
        chrono::NaiveDate::from_ymd_opt(2025, 12, 30),
        chrono::NaiveDate::from_ymd_opt(2026, 1, 1),
        chrono::NaiveDate::from_ymd_opt(2026, 2, 1),
    ];
    let entries = (0..24_000)
        .map(|i| {
            let mut entry = Entry::selected(format!("camera/{i}.jpg").into());
            let k = i % 6;
            entry.online_only = k >= 4;
            // Include an online-only placeholder with cached metadata. It must
            // stay in a single group with the other unavailable photographs.
            entry.taken = dates
                .get(if k == 4 { 1 } else { k })
                .and_then(|day| day.unwrap().and_hms_opt(8, 0, 0));
            entry
        })
        .collect::<Vec<_>>();
    let mut groups = super::groups::Groups::default();
    groups.period = 3;
    groups.stacks = true;
    let mut matches = None;
    groups.filter(&entries, &mut matches);
    assert_eq!(matches.as_ref().unwrap().len(), 12_003);
    let navigator = &groups.dates;
    let years = &navigator.years;
    assert_eq!(years.len(), 2);
    assert_eq!((years[0].number, years[0].span.count), (2026, 8000));
    assert_eq!(years[0].months.len(), 2);
    let (month, span) = years[0].months[1];
    assert_eq!((month, span.first, span.count), (1, 1, 4000));
    assert_eq!(years[1].span.first, 2);
    assert_eq!(navigator.missing.unwrap().first, 3);
    assert_eq!(navigator.missing.unwrap().count, 4000);
    assert_eq!(navigator.online.unwrap().first, 4003);
    assert_eq!(navigator.online.unwrap().count, 8000);
    groups.layout(6, 12_003);
    assert_eq!(
        groups
            .rows
            .iter()
            .filter_map(|r| r.heading.as_deref())
            .collect::<Vec<_>>(),
        ["2026", "2025", "Missing capture date", "Online only"]
    );
    // The same index must reflect only the live search after the user types.
    matches = Some(vec![0, 1, 3, 6]);
    groups.filter(&entries, &mut matches);
    assert_eq!(matches.unwrap(), [1, 0, 3]);
    assert!(groups.dates.online.is_none());
    assert_eq!(groups.dates.years[1].span.count, 2);
    assert_eq!(groups.dates.missing.unwrap().count, 1);
}
