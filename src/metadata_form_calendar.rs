//! The picker edits a local wall clock. Only Apply changes the field.
use super::{ActionButton, Glyph, egui, privacy, tr};
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};

pub(super) struct Calendar {
    year: i32,
    month: u32,
    day: u32,
    time: [u32; 3],
}

impl Calendar {
    fn new(text: &str) -> Self {
        let date = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
            .ok()
            .filter(|d| (1..=9999).contains(&d.year()) && d.nanosecond() == 0)
            .unwrap_or_else(|| {
                chrono::Local::now()
                    .date_naive()
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
            });
        Self {
            year: date.year(),
            month: date.month(),
            day: date.day(),
            time: [date.hour(), date.minute(), date.second()],
        }
    }

    fn month_start(&self) -> NaiveDate {
        NaiveDate::from_ymd_opt(self.year, self.month, 1).unwrap()
    }

    fn move_month(&mut self, delta: i32) {
        let index = ((self.year - 1) * 12 + self.month as i32 - 1 + delta).clamp(0, 9999 * 12 - 1);
        self.year = index / 12 + 1;
        self.month = (index % 12 + 1) as u32;
        self.day = self.day.min(self.month_start().num_days_in_month() as u32);
    }

    fn value(&self) -> String {
        let [h, m, s] = self.time;
        format!(
            "{:04}-{:02}-{:02} {h:02}:{m:02}:{s:02}",
            self.year, self.month, self.day
        )
    }

    fn controls(&mut self, ui: &mut egui::Ui, current: &mut String) {
        let height = ui.ctx().content_rect().height();
        let width = (ui.ctx().content_rect().width() - 42.).clamp(228., 280.);
        let touch = crate::theme::touch(ui.ctx());
        let cell = egui::vec2(
            (width - 12.) / 7.,
            ((height - 188.) / 6.).clamp(19., if touch { 36. } else { 27. }),
        );
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 3.;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.year > 1 || self.month > 1,
                    ActionButton::new(Glyph::Previous, "Previous month").compact(true),
                )
                .clicked()
            {
                self.move_month(-1);
            }
            ui.add_sized(
                [62., 26.],
                egui::DragValue::new(&mut self.year).range(1..=9999),
            )
            .on_hover_text(tr("Year"));
            ui.label("–");
            ui.add_sized(
                [43., 26.],
                egui::DragValue::new(&mut self.month)
                    .range(1..=12)
                    .min_decimals(0)
                    .custom_formatter(|v, _| format!("{v:02.0}")),
            )
            .on_hover_text(tr("Month"));
            self.move_month(0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.year < 9999 || self.month < 12,
                        ActionButton::new(Glyph::Next, "Next month").compact(true),
                    )
                    .clicked()
                {
                    self.move_month(1);
                }
            });
        });
        let first = self.month_start();
        let offset = first.weekday().num_days_from_monday();
        let days = first.num_days_in_month() as u32;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2., 1.);
            ui.spacing_mut().interact_size = cell;
            ui.horizontal(|ui| {
                for name in crate::i18n::native("Mo Tu We Th Fr Sa Su").split_whitespace() {
                    let caption = egui::RichText::new(crate::i18n::paint_command(name))
                        .weak()
                        .small();
                    ui.add_sized([cell.x, 16.], egui::Label::new(caption).truncate());
                }
            });
            for week in 0..6 {
                ui.horizontal(|ui| {
                    for slot in week * 7..week * 7 + 7 {
                        if (offset..offset + days).contains(&slot) {
                            let day = slot - offset + 1;
                            if ui
                                .add_sized(
                                    cell,
                                    egui::Button::selectable(self.day == day, day.to_string()),
                                )
                                .clicked()
                            {
                                self.day = day;
                            }
                        } else {
                            ui.allocate_space(cell);
                        }
                    }
                });
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            for (n, (part, label)) in self
                .time
                .iter_mut()
                .zip(["Hours", "Minutes", "Seconds"])
                .enumerate()
            {
                if n > 0 {
                    ui.label("∶");
                }
                ui.add_sized(
                    [48., 26.],
                    egui::DragValue::new(part)
                        .range(0..=if n == 0 { 23 } else { 59 })
                        .custom_formatter(|v, _| format!("{v:02.0}")),
                )
                .on_hover_text(tr(label));
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add(ActionButton::new(Glyph::Check, "Apply").active(true))
                .clicked()
            {
                *current = self.value();
                ui.close();
            }
            if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                ui.close();
            }
        });
    }
}

pub(super) fn date_field(
    ui: &mut egui::Ui,
    label: egui::Id,
    value: &mut String,
    calendar: &mut Option<Calendar>,
) {
    ui.horizontal(|ui| {
        let button = ActionButton::new(Glyph::Grid, "Calendar").compact(true);
        let width =
            (ui.available_width() - button.width(ui) - ui.spacing().item_spacing.x - 16.).max(100.);
        ui.add(
            egui::TextEdit::singleline(value)
                .desired_width(width)
                .hint_text(privacy::FORMAT_HINT)
                .margin(egui::Margin::symmetric(8, 6)),
        )
        .labelled_by(label);
        let open = ui.add(button);
        if open.clicked() {
            *calendar = Some(Calendar::new(value));
        }
        egui::Popup::from_toggle_button_response(&open)
            .frame(crate::theme::menu_frame(ui.style()))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                if let Some(calendar) = calendar {
                    calendar.controls(ui, value);
                }
            });
    });
}

#[test]
fn stepping_across_short_months_and_year_limits_preserves_the_wall_clock() {
    for (start, step, end) in [
        ("2024-01-31", 1, "2024-02-29"),
        ("2024-02-29", 12, "2025-02-28"),
        ("2024-12-31", 1, "2025-01-31"),
        ("0001-01-01", -1, "0001-01-01"),
        ("9999-12-31", 1, "9999-12-31"),
    ] {
        let mut d = Calendar::new(&format!("{start} 15:48:30"));
        d.move_month(step);
        assert_eq!(d.value(), format!("{end} 15:48:30"));
    }
}
