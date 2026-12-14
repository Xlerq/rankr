use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use chrono::{Days, NaiveDate};
use web_sys::{Element, Event, KeyboardEvent, PointerEvent, WheelEvent};

use crate::viewport::{LEFT_PERCENT, Viewport, WIDTH_PERCENT};

use super::{
    JsValue, attr, child, children, decimal, display, hidden, listen, number, percent, set,
    visibility,
};

struct Candle {
    node: Element,
    wick: Element,
    body: Element,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
}

#[derive(Default)]
struct Day {
    candle: Option<Candle>,
    score: Option<(Element, String)>,
}

#[derive(Clone, Copy)]
struct Drag {
    id: i32,
    x: f64,
    range: Viewport,
}

struct Chart {
    panel: Element,
    svg: Element,
    dates: Vec<NaiveDate>,
    days: Vec<Day>,
    range: Viewport,
    quarter: Viewport,
    first_score: Option<NaiveDate>,
    drag: Option<Drag>,
    bounds: Option<(f64, f64)>,
    tooltip: Element,
    cursor: Element,
    crosshair: Element,
    price_line: Element,
    price_label: Element,
    range_label: Element,
    price_ticks: Vec<Element>,
    time_labels: Vec<Element>,
    price_top: f64,
    price_bottom: f64,
}

pub(super) fn mount(panel: Element) -> Result<(), JsValue> {
    let Some(svg) = panel.query_selector(".price-score-chart")? else {
        return Ok(());
    };
    let (dates, days): (Vec<_>, Vec<_>) = read_days(&svg)?.into_iter().unzip();
    if dates.is_empty() {
        return Ok(());
    }
    let crosshair = child(&svg, ".price-crosshair")?;
    let quarter = date_range(&dates, attr(&svg, "data-quarter-start").parse().ok());
    let chart = Rc::new(RefCell::new(Chart {
        first_score: attr(&panel, "data-first-score").parse().ok(),
        tooltip: child(&panel, "[data-tooltip]")?,
        cursor: child(&svg, ".chart-cursor")?,
        price_line: child(&crosshair, "line")?,
        price_label: child(&crosshair, "text")?,
        range_label: child(&panel, "[data-range-label]")?,
        price_ticks: children(&svg, ".price-chart .grid-line")?,
        time_labels: children(&svg, ".time-axis text")?,
        price_top: number(&svg, "data-price-top"),
        price_bottom: number(&svg, "data-price-bottom"),
        svg: svg.clone(),
        panel: panel.clone(),
        dates,
        days,
        quarter,
        range: quarter,
        crosshair,
        drag: None,
        bounds: None,
    }));
    bind_ranges(&panel, &chart)?;
    bind_zoom(&svg, &chart)?;
    bind_pointer(&svg, &chart)?;
    bind_keyboard(&svg, &chart)?;
    chart.borrow_mut().draw(quarter);
    hidden(&child(&panel, ".chart-controls")?, false);
    Ok(())
}

// Candles and scores share the date axis. Either one may be absent on a given date.
fn read_days(svg: &Element) -> Result<BTreeMap<NaiveDate, Day>, JsValue> {
    let mut days = BTreeMap::<NaiveDate, Day>::new();
    for node in children(svg, ".candle")? {
        let Ok(date) = attr(&node, "data-date").parse() else {
            continue;
        };
        let candle = Candle {
            wick: child(&node, "line")?,
            body: child(&node, "rect")?,
            open: number(&node, "data-open"),
            high: number(&node, "data-high"),
            low: number(&node, "data-low"),
            close: number(&node, "data-close"),
            node,
        };
        days.entry(date).or_default().candle = Some(candle);
    }
    for node in children(svg, "[data-score]")? {
        let Ok(date) = attr(&node, "data-date").parse() else {
            continue;
        };
        let value = attr(&node, "data-score");
        days.entry(date).or_default().score = Some((node, value));
    }
    Ok(days)
}

fn bind_ranges(panel: &Element, chart: &Rc<RefCell<Chart>>) -> Result<(), JsValue> {
    for button in children(panel, "[data-range]")? {
        let choice = attr(&button, "data-range");
        let state = Rc::clone(chart);
        listen::<Event>(&button, "click", move |_| {
            let mut state = state.borrow_mut();
            let range = match choice.as_str() {
                "all" => Viewport::all(state.dates.len()),
                "quarter" => state.quarter,
                "scores" => date_range(&state.dates, state.first_score),
                "365" => date_range(
                    &state.dates,
                    state
                        .dates
                        .last()
                        .and_then(|d| d.checked_sub_days(Days::new(364))),
                ),
                _ => return,
            };
            state.draw(range);
        })?;
    }
    Ok(())
}

fn bind_zoom(svg: &Element, chart: &Rc<RefCell<Chart>>) -> Result<(), JsValue> {
    let state = Rc::clone(chart);
    listen::<WheelEvent>(svg, "wheel", move |event| {
        if !event.ctrl_key() {
            return;
        }
        event.prevent_default();
        let mut state = state.borrow_mut();
        let anchor = state.pointer_fraction(event.client_x());
        let factor = (event.delta_y().clamp(-500.0, 500.0) * 0.002).exp();
        let range = state.range.zoom(state.dates.len(), factor, anchor);
        state.draw(range);
        state.show_value(event.client_x(), event.client_y());
    })?;
    Ok(())
}

fn bind_pointer(svg: &Element, chart: &Rc<RefCell<Chart>>) -> Result<(), JsValue> {
    let state = Rc::clone(chart);
    listen::<PointerEvent>(svg, "pointerdown", move |event| {
        let mut state = state.borrow_mut();
        if event.button() == 0
            && state.drag.is_none()
            && state.svg.set_pointer_capture(event.pointer_id()).is_ok()
        {
            state.drag = Some(Drag {
                id: event.pointer_id(),
                x: f64::from(event.client_x()),
                range: state.range,
            });
            let _ = state.panel.class_list().add_1("dragging");
        }
    })?;
    let state = Rc::clone(chart);
    listen::<PointerEvent>(svg, "pointermove", move |event| {
        let mut state = state.borrow_mut();
        if let Some(drag) = state.drag {
            if drag.id != event.pointer_id() {
                return;
            }
            let width = state.svg.get_bounding_client_rect().width() * (WIDTH_PERCENT / 100.0);
            if width > 0.0 {
                let delta = (drag.x - f64::from(event.client_x())) / width * drag.range.len as f64;
                let range = drag.range.pan(state.dates.len(), delta);
                state.draw(range);
            }
        }
        state.show_value(event.client_x(), event.client_y());
    })?;
    for name in ["pointerup", "pointercancel", "lostpointercapture"] {
        let state = Rc::clone(chart);
        listen::<PointerEvent>(svg, name, move |event| {
            let mut state = state.borrow_mut();
            if state.drag.is_some_and(|drag| drag.id == event.pointer_id()) {
                state.drag = None;
                let _ = state.panel.class_list().remove_1("dragging");
            }
        })?;
    }
    let state = Rc::clone(chart);
    listen::<PointerEvent>(svg, "pointerleave", move |_| {
        let state = state.borrow();
        if state.drag.is_none() {
            state.clear_hover();
        }
    })?;
    Ok(())
}

fn bind_keyboard(svg: &Element, chart: &Rc<RefCell<Chart>>) -> Result<(), JsValue> {
    let state = Rc::clone(chart);
    listen::<KeyboardEvent>(svg, "keydown", move |event| {
        let mut state = state.borrow_mut();
        let count = state.dates.len();
        let step = (state.range.len as f64 / 4.0).round().max(1.0);
        let range = match event.key().as_str() {
            "Home" => Viewport::all(count),
            "+" | "=" => state.range.zoom(count, 0.5, 0.5),
            "-" => state.range.zoom(count, 2.0, 0.5),
            "ArrowLeft" => state.range.pan(count, -step),
            "ArrowRight" => state.range.pan(count, step),
            _ => return,
        };
        event.prevent_default();
        state.draw(range);
    })?;
    Ok(())
}

fn date_range(dates: &[NaiveDate], start: Option<NaiveDate>) -> Viewport {
    let start = start
        .map_or(0, |date| dates.partition_point(|d| *d < date))
        .min(dates.len() - 1);
    Viewport {
        start,
        len: dates.len() - start,
    }
}

impl Chart {
    fn draw(&mut self, range: Viewport) {
        self.range = range;
        self.bounds = self.price_bounds();
        self.draw_days();
        self.draw_price_ticks();
        self.draw_time_axis();
        self.clear_hover();
    }

    fn price_bounds(&self) -> Option<(f64, f64)> {
        let (low, high) = self.days[self.range.indices()]
            .iter()
            .filter_map(|day| day.candle.as_ref())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), candle| {
                (low.min(candle.low), high.max(candle.high))
            });
        if !low.is_finite() {
            return None;
        }
        let padding = ((high - low) * 0.06).max(0.01);
        let bottom = (low - padding).max(0.0);
        let top = high + padding;
        Some((bottom, top))
    }

    fn draw_days(&self) {
        let range = self.range;
        let (bottom, top) = self.bounds.unwrap_or((0.0, 1.0));
        let y = |value| {
            self.price_top + (top - value) / (top - bottom) * (self.price_bottom - self.price_top)
        };
        let width = (WIDTH_PERCENT / range.len as f64 * 0.65).min(1.2);
        for (index, day) in self.days.iter().enumerate() {
            let show = range.indices().contains(&index);
            let x = range.x(index);
            if let Some(candle) = &day.candle {
                display(&candle.node, show);
                if show {
                    percent(&candle.wick, "x1", x);
                    percent(&candle.wick, "x2", x);
                    set(&candle.wick, "y1", y(candle.high));
                    set(&candle.wick, "y2", y(candle.low));
                    percent(&candle.body, "x", x - width / 2.0);
                    percent(&candle.body, "width", width);
                    set(&candle.body, "y", y(candle.open.max(candle.close)));
                    set(
                        &candle.body,
                        "height",
                        (y(candle.open) - y(candle.close)).abs().max(1.0),
                    );
                }
            }
            if let Some((node, score)) = &day.score {
                display(node, show);
                if show && score == "0" {
                    percent(node, "x1", x - width / 2.0);
                    percent(node, "x2", x + width / 2.0);
                } else if show {
                    percent(node, "x", x - width / 2.0);
                    percent(node, "width", width);
                }
            }
        }
    }

    fn draw_price_ticks(&self) {
        for (i, line) in self.price_ticks.iter().enumerate() {
            let show = self.bounds.is_some();
            display(line, show);
            if let Some(left) = line.next_element_sibling()
                && let Some(right) = left.next_element_sibling()
            {
                for label in [left, right] {
                    display(&label, show);
                    if let Some((bottom, top)) = self.bounds {
                        label.set_text_content(Some(&format!(
                            "{:.2}",
                            top - i as f64 / 4.0 * (top - bottom)
                        )));
                    }
                }
            }
        }
    }

    fn draw_time_axis(&self) {
        let range = self.range;
        let count = self.time_labels.len().min(range.len).min(6);
        for (i, label) in self.time_labels.iter().enumerate() {
            display(label, i < count);
            if i < count {
                let position = range.start + (range.len - 1) * i / count.saturating_sub(1).max(1);
                label.set_text_content(Some(&self.dates[position].to_string()));
                percent(label, "x", range.x(position));
                set(
                    label,
                    "text-anchor",
                    if i == 0 {
                        "start"
                    } else if i + 1 == count {
                        "end"
                    } else {
                        "middle"
                    },
                );
            }
        }
        let first = self.dates[range.start];
        let last = self.dates[range.indices().end - 1];
        self.range_label
            .set_text_content(Some(&format!("{first} — {last}")));
        set(&self.svg, "data-visible-start", first);
        set(&self.svg, "data-visible-end", last);
    }

    fn pointer_fraction(&self, x: i32) -> f64 {
        let bounds = self.svg.get_bounding_client_rect();
        if bounds.width() <= 0.0 {
            return 0.5;
        }
        (((f64::from(x) - bounds.left()) / bounds.width() - LEFT_PERCENT / 100.0)
            / (WIDTH_PERCENT / 100.0))
            .clamp(0.0, 1.0)
    }

    fn clear_hover(&self) {
        visibility(&self.cursor, false);
        visibility(&self.crosshair, false);
        self.tooltip.set_text_content(None);
    }

    fn show_value(&self, x: i32, y: i32) {
        let index = self.range.at(self.pointer_fraction(x));
        let day = &self.days[index];
        let price = day.candle.as_ref().map_or_else(
            || "brak świecy".to_owned(),
            |c| {
                format!(
                    "O {} · H {} · L {} · C {}",
                    decimal(c.open),
                    decimal(c.high),
                    decimal(c.low),
                    decimal(c.close)
                )
            },
        );
        let score = day.score.as_ref().map_or_else(
            || "brak".to_owned(),
            |(node, score)| format!("{score} · {}", attr(node, "data-origin")),
        );
        self.tooltip.set_text_content(Some(&format!(
            "{} · {price} · Ocena: {score}",
            self.dates[index]
        )));
        percent(&self.cursor, "x1", self.range.x(index));
        percent(&self.cursor, "x2", self.range.x(index));
        visibility(&self.cursor, true);

        self.show_crosshair(f64::from(y) - self.svg.get_bounding_client_rect().top());
    }

    fn show_crosshair(&self, y: f64) {
        if let Some((bottom, top)) = self.bounds
            && (self.price_top..=self.price_bottom).contains(&y)
        {
            let price =
                top - (y - self.price_top) / (self.price_bottom - self.price_top) * (top - bottom);
            set(&self.price_line, "y1", y);
            set(&self.price_line, "y2", y);
            set(
                &self.price_label,
                "y",
                if y < self.price_top + 22.0 {
                    y + 18.0
                } else {
                    y - 7.0
                },
            );
            self.price_label.set_text_content(Some(&decimal(price)));
            visibility(&self.crosshair, true);
        } else {
            visibility(&self.crosshair, false);
        }
    }
}
