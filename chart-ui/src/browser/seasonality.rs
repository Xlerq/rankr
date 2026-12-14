use std::{cell::RefCell, rc::Rc};

use web_sys::{Element, Event, KeyboardEvent, PointerEvent};

use super::{
    JsValue, attr, child, children, decimal, document, hidden, listen, number, set, visibility,
};

struct Series {
    kind: String,
    label: String,
    points: Vec<Element>,
}

struct Chart {
    panel: Element,
    svg: Element,
    cursor: Element,
    tooltip: Element,
    heading: Element,
    values: Element,
    series: Vec<Series>,
    reference: usize,
    active: Option<usize>,
}

pub(super) fn mount(panel: Element) -> Result<(), JsValue> {
    let svg = child(&panel, ".seasonality-chart")?;
    let series = children(&svg, "[data-series]")?
        .into_iter()
        .map(|line| {
            Ok(Series {
                kind: attr(&line, "data-series"),
                label: attr(&line, "data-label"),
                points: children(&line, "[data-return]")?,
            })
        })
        .collect::<Result<Vec<_>, JsValue>>()?;
    // The longest series covers every session that can be selected.
    let Some((reference, _)) = series
        .iter()
        .enumerate()
        .max_by_key(|(_, line)| line.points.len())
        .filter(|(_, line)| !line.points.is_empty())
    else {
        return Ok(());
    };
    let tooltip = child(&panel, ".season-tooltip")?;
    let chart = Rc::new(RefCell::new(Chart {
        cursor: child(&svg, ".chart-cursor")?,
        heading: child(&tooltip, "strong")?,
        values: child(&tooltip, ".season-tooltip-values")?,
        svg: svg.clone(),
        tooltip,
        panel,
        series,
        reference,
        active: None,
    }));
    let state = chart.clone();
    listen::<PointerEvent>(&svg, "pointermove", move |event| {
        state.borrow_mut().hover(&event);
    })?;
    for name in ["pointerleave", "blur"] {
        let state = chart.clone();
        listen::<Event>(&svg, name, move |_| state.borrow_mut().select(None))?;
    }
    listen::<KeyboardEvent>(&svg, "keydown", move |event| {
        let delta = match event.key().as_str() {
            "ArrowLeft" => -1,
            "ArrowRight" => 1,
            _ => return,
        };
        event.prevent_default();
        let mut state = chart.borrow_mut();
        let index = state
            .active
            .map_or(0, |i| i.saturating_add_signed(delta))
            .min(state.points().len() - 1);
        let y = state.points()[index].get_bounding_client_rect().top();
        state.select(Some(index));
        state.position(index, y);
    })
}

impl Chart {
    fn hover(&mut self, event: &PointerEvent) {
        let area = self.svg.get_bounding_client_rect();
        let y = f64::from(event.client_y());
        if area.width() <= 0.0
            || y < area.top() + number(&self.cursor, "y1")
            || y > area.top() + number(&self.cursor, "y2")
        {
            self.select(None);
            return;
        }
        let x = (f64::from(event.client_x()) - area.left()) / area.width() * 100.0;
        if let Some((index, _)) = self.points().iter().enumerate().min_by(|(_, a), (_, b)| {
            (number(a, "cx") - x)
                .abs()
                .total_cmp(&(number(b, "cx") - x).abs())
        }) {
            self.select(Some(index));
            self.position(index, y);
        }
    }

    fn points(&self) -> &[Element] {
        &self.series[self.reference].points
    }

    fn select(&mut self, index: Option<usize>) {
        if index == self.active {
            return;
        }
        for line in &self.series {
            if let Some(point) = self.active.and_then(|i| line.points.get(i)) {
                let _ = point.class_list().remove_1("season-active");
            }
        }
        self.active = index;
        visibility(&self.cursor, index.is_some());
        hidden(&self.tooltip, index.is_none());
        let Some(index) = index else {
            return;
        };
        let Ok(document) = document(&self.panel) else {
            return;
        };
        let x = attr(&self.points()[index], "cx");
        set(&self.cursor, "x1", &x);
        set(&self.cursor, "x2", &x);
        self.heading
            .set_text_content(Some(&format!("Sesja {}", index + 1)));
        self.values.set_text_content(None);
        for line in &self.series {
            let Some(point) = line.points.get(index) else {
                continue;
            };
            let _ = point.class_list().add_1("season-active");
            if let (Ok(row), Ok(label), Ok(value)) = (
                document.create_element("div"),
                document.create_element("span"),
                document.create_element("span"),
            ) {
                row.set_class_name(&format!("season-tooltip-row season-{}", line.kind));
                label.set_text_content(Some(&line.label));
                let change = number(point, "data-return") * 100.0;
                let signed = if change > 0.0 {
                    format!("+{}", decimal(change))
                } else {
                    decimal(change)
                };
                value.set_text_content(Some(&format!("{signed}%")));
                let _ = row.append_child(&label);
                let _ = row.append_child(&value);
                let _ = self.values.append_child(&row);
            }
        }
    }

    fn position(&self, index: usize, client_y: f64) {
        let area = self.svg.get_bounding_client_rect();
        let container = self.panel.get_bounding_client_rect();
        let tooltip = self.tooltip.get_bounding_client_rect();
        let x = area.left() + number(&self.points()[index], "cx") / 100.0 * area.width()
            - container.left();
        let y = client_y - container.top();
        let viewport_bottom = web_sys::window()
            .and_then(|w| w.inner_height().ok())
            .and_then(|height| height.as_f64())
            .unwrap_or(container.bottom());
        let bottom = container.bottom().min(viewport_bottom) - container.top();
        let left = if x + tooltip.width() + 14.0 <= container.width() {
            x + 14.0
        } else {
            x - tooltip.width() - 14.0
        };
        let top = if y + tooltip.height() + 14.0 <= bottom {
            y + 14.0
        } else {
            y - tooltip.height() - 14.0
        };
        set(
            &self.tooltip,
            "style",
            format!("left:{}px;top:{}px", left.max(8.0), top.max(8.0)),
        );
    }
}
