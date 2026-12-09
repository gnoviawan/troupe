//! A date and time field (`input type="datetime-local"` in `fields.tsx`).
//! The closed control shows the en-US value Chromium paints (`MM/DD/YYYY, h:MM AM`)
//! and a calendar icon. Opening it shows a month grid and the time.

use std::rc::Rc;

use rune::{El, col, el, icon, row, text};
use theme::Tokens;

use super::floating::{Placement, anchor};
use super::{Close, popover_surface};
use crate::type_::sans;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

/// A local minute. `hour` is 0..=23.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Minute {
    pub year: i64,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

/// `MM/DD/YYYY, h:MM AM`, the closed `datetime-local` field in en-US Chromium.
pub fn field_text(value: Minute) -> String {
    let (h12, half) = match value.hour {
        0 => (12, "AM"),
        1..=11 => (value.hour, "AM"),
        12 => (12, "PM"),
        _ => (value.hour - 12, "PM"),
    };
    format!(
        "{:02}/{:02}/{:04}, {}:{:02} {}",
        value.month, value.day, value.year, h12, value.minute, half
    )
}

/// Sunday is column 0. Days outside `month` are `None`.
pub fn month_cells(year: i64, month: u8) -> [Option<u8>; 42] {
    let mut cells = [None; 42];
    let start = weekday(year, month, 1) as usize;
    for day in 1..=month_length(year, month) {
        cells[start + day as usize - 1] = Some(day);
    }
    cells
}

/// `delta` months from `(year, month)`. `month` stays 1..=12.
pub fn add_months(year: i64, month: u8, delta: i32) -> (i64, u8) {
    let index = year * 12 + (month as i64 - 1) + delta as i64;
    (index.div_euclid(12), index.rem_euclid(12) as u8 + 1)
}

fn month_length(year: i64, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
                29
            } else {
                28
            }
        }
    }
}

/// Sakamoto's method. Sunday is 0.
fn weekday(year: i64, month: u8, day: u8) -> u8 {
    let table = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut year = year;
    if month < 3 {
        year -= 1;
    }
    let sum = year + year / 4 - year / 100 + year / 400 + table[month as usize - 1] + day as i64;
    sum.rem_euclid(7) as u8
}

fn clamp_day(year: i64, month: u8, day: u8) -> u8 {
    day.min(month_length(year, month))
}

type Change = Rc<dyn Fn(El, Minute) -> El>;

/// `DateTimeField::new("run-at").value(minute).label("Run at").open(..).on_open(..).on_change(..).on_close(..).build(t, &mut layer)`.
/// The trigger is keyed `{key}`. The open panel is `{key}-panel`.
pub struct DateTimeField {
    key: String,
    value: Minute,
    label: String,
    open: bool,
    touch: bool,
    toggle: Option<Box<dyn FnOnce(El) -> El>>,
    change: Option<Change>,
    close: Option<Close>,
}

impl DateTimeField {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: Minute {
                year: 1970,
                month: 1,
                day: 1,
                hour: 0,
                minute: 0,
            },
            label: String::new(),
            open: false,
            touch: false,
            toggle: None,
            change: None,
            close: None,
        }
    }

    pub fn value(mut self, value: Minute) -> Self {
        self.value = value;
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    pub fn on_open<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.toggle = Some(Box::new(move |e: El| e.on_press(f)));
        self
    }

    pub fn on_change<S: 'static>(mut self, f: impl Fn(&mut S, Minute) + Clone + 'static) -> Self {
        self.change = Some(Rc::new(move |e: El, value| {
            let f = f.clone();
            e.on_press(move |s: &mut S| f(s, value))
        }));
        self
    }

    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.close = Some(Close::new(f));
        self
    }

    pub fn build(mut self, t: &Tokens, layer: &mut Vec<El>) -> El {
        let c = &t.colors;
        let height = if self.touch { 44.0 } else { 36.0 };
        let font = if self.touch { 15.0 } else { 14.0 };
        let calendar = theme::icons::named("Calendar").expect("bundled icon");
        let mut trigger = row()
            .key(self.key.clone())
            .role("combobox")
            .label(self.label.clone())
            .expanded(self.open)
            .w_full()
            .h(height)
            .px(12.0)
            .items_center()
            .justify_between()
            .radius(8.0)
            .fill(c.card)
            .border(1.0, c.border.alpha(0.6))
            .focusable(true)
            .child(
                text(field_text(self.value))
                    .font(sans(font, 400.0, 20.0))
                    .color(c.foreground)
                    .truncate()
                    .shrink(),
            )
            .child(icon(calendar, 16.0).color(c.muted_foreground).a11y_hidden());
        if let Some(toggle) = self.toggle.take() {
            trigger = toggle(trigger);
        }
        let close = self.close.clone();
        let change = self.change.clone();
        let (Some(close), Some(change), true) = (close, change, self.open) else {
            return trigger;
        };
        let panel_key = format!("{}-panel", self.key);
        let panel = close.surface(popover_surface(
            t,
            self.panel(t, &change).key(panel_key),
            8.0,
        ));
        layer.push(anchor(panel, &self.key, Placement::BottomStart, 4.0));
        trigger
    }

    fn panel(&self, t: &Tokens, change: &Change) -> El {
        let value = self.value;
        let (prev_year, prev_month) = add_months(value.year, value.month, -1);
        let (next_year, next_month) = add_months(value.year, value.month, 1);
        col()
            .w(280.0)
            .padding(8.0)
            .gap(8.0)
            .child(self.month_row(t, change, prev_year, prev_month, next_year, next_month))
            .child(self.weekdays(t))
            .child(self.days(t, change))
            .child(self.time_row(t, change))
    }

    fn month_row(
        &self,
        t: &Tokens,
        change: &Change,
        prev_year: i64,
        prev_month: u8,
        next_year: i64,
        next_month: u8,
    ) -> El {
        let value = self.value;
        let title = format!("{} {}", MONTHS[value.month as usize - 1], value.year);
        row()
            .w_full()
            .items_center()
            .justify_between()
            .child(self.step(
                t,
                change,
                "Previous month",
                Minute {
                    year: prev_year,
                    month: prev_month,
                    day: clamp_day(prev_year, prev_month, value.day),
                    ..value
                },
                "ChevronLeft",
            ))
            .child(
                text(title)
                    .font(sans(13.0, 500.0, 18.0))
                    .color(t.colors.foreground),
            )
            .child(self.step(
                t,
                change,
                "Next month",
                Minute {
                    year: next_year,
                    month: next_month,
                    day: clamp_day(next_year, next_month, value.day),
                    ..value
                },
                "ChevronRight",
            ))
    }

    fn weekdays(&self, t: &Tokens) -> El {
        row().w_full().children(WEEKDAYS.iter().map(|name| {
            row().w(36.0).h(24.0).center().child(
                text((*name).to_owned())
                    .font(sans(11.0, 500.0, 16.0))
                    .color(t.colors.muted_foreground),
            )
        }))
    }

    fn days(&self, t: &Tokens, change: &Change) -> El {
        let value = self.value;
        let cells = month_cells(value.year, value.month);
        let mut grid = col().w_full().gap(2.0);
        for week in 0..6 {
            let mut line = row().w_full().gap(2.0);
            for column in 0..7 {
                let cell = cells[week * 7 + column];
                line = line.child(self.day_cell(t, change, cell));
            }
            grid = grid.child(line);
        }
        grid
    }

    fn day_cell(&self, t: &Tokens, change: &Change, day: Option<u8>) -> El {
        let c = &t.colors;
        let Some(day) = day else {
            return el().w(36.0).h(32.0);
        };
        let picked = day == self.value.day;
        let mut cell = row()
            .key(format!("{}-day-{day}", self.key))
            .role("button")
            .label(format!("{day}"))
            .w(36.0)
            .h(32.0)
            .center()
            .radius(6.0)
            .child(
                text(format!("{day}"))
                    .font(sans(12.0, 400.0, 16.0))
                    .color(if picked {
                        c.primary_foreground
                    } else {
                        c.foreground
                    }),
            );
        if picked {
            cell = cell.fill(c.primary);
        }
        let next = Minute { day, ..self.value };
        change(cell, next)
    }

    fn time_row(&self, t: &Tokens, change: &Change) -> El {
        let value = self.value;
        let hour = if value.hour == 0 {
            12
        } else if value.hour > 12 {
            value.hour - 12
        } else {
            value.hour
        };
        let half = if value.hour < 12 { "AM" } else { "PM" };
        let next_hour = Minute {
            hour: (value.hour + 1) % 24,
            ..value
        };
        let prev_hour = Minute {
            hour: (value.hour + 23) % 24,
            ..value
        };
        let next_minute = Minute {
            minute: (value.minute + 1) % 60,
            ..value
        };
        let prev_minute = Minute {
            minute: (value.minute + 59) % 60,
            ..value
        };
        let flipped = Minute {
            hour: (value.hour + 12) % 24,
            ..value
        };
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(self.step(t, change, "Earlier hour", prev_hour, "ChevronLeft"))
            .child(
                text(format!("{hour}"))
                    .font(sans(13.0, 500.0, 18.0))
                    .color(t.colors.foreground),
            )
            .child(self.step(t, change, "Later hour", next_hour, "ChevronRight"))
            .child(
                text(":".to_owned())
                    .font(sans(13.0, 500.0, 18.0))
                    .color(t.colors.muted_foreground),
            )
            .child(self.step(t, change, "Earlier minute", prev_minute, "ChevronLeft"))
            .child(
                text(format!("{:02}", value.minute))
                    .font(sans(13.0, 500.0, 18.0))
                    .color(t.colors.foreground),
            )
            .child(self.step(t, change, "Later minute", next_minute, "ChevronRight"))
            .child(self.word(t, change, half, flipped))
    }

    fn word(&self, t: &Tokens, change: &Change, name: &str, next: Minute) -> El {
        let button = row()
            .role("button")
            .label(name.to_owned())
            .h(28.0)
            .px(8.0)
            .center()
            .radius(6.0)
            .border(1.0, t.colors.border)
            .child(
                text(name.to_owned())
                    .font(sans(12.0, 500.0, 16.0))
                    .color(t.colors.foreground),
            );
        change(button, next)
    }

    fn step(&self, t: &Tokens, change: &Change, name: &str, next: Minute, glyph: &str) -> El {
        let c = &t.colors;
        let icon_el = icon(theme::icons::named(glyph).expect("bundled icon"), 14.0)
            .color(c.foreground)
            .a11y_hidden();
        let button = row()
            .role("button")
            .label(name.to_owned())
            .w(28.0)
            .h(28.0)
            .center()
            .radius(6.0)
            .child(icon_el);
        change(button, next)
    }
}

#[cfg(test)]
#[path = "datetime_tests.rs"]
mod tests;
