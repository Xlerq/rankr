mod history;
mod seasonality;

use wasm_bindgen::{JsCast, JsValue, prelude::*};
use web_sys::{AddEventListenerOptions, Document, Element, Event, HtmlSelectElement};

#[wasm_bindgen(start)]
fn start() -> Result<(), JsValue> {
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or("Missing browser document")?;
    for (selector, mount) in [
        (
            "[data-history-chart]",
            history::mount as fn(Element) -> Result<(), JsValue>,
        ),
        ("[data-seasonality]", seasonality::mount),
    ] {
        let panels = document.query_selector_all(selector)?;
        for i in 0..panels.length() {
            if let Some(panel) = panels.item(i).and_then(|node| node.dyn_into().ok())
                && let Err(error) = mount(panel)
            {
                web_sys::console::error_1(&error);
            }
        }
    }
    if let Some(select) = document.query_selector(".company-selector[action='/historia'] select")? {
        let input: HtmlSelectElement = select.clone().dyn_into()?;
        listen::<Event>(&select, "change", move |_| {
            if let Some(form) = input.form() {
                let _ = form.request_submit();
            }
        })?;
    }
    Ok(())
}

fn listen<E: JsCast + 'static>(
    node: &Element,
    name: &str,
    mut callback: impl FnMut(E) + 'static,
) -> Result<(), JsValue> {
    let handler = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        if let Ok(event) = event.dyn_into() {
            callback(event);
        }
    });
    let options = AddEventListenerOptions::new();
    options.set_passive(false);
    node.add_event_listener_with_callback_and_add_event_listener_options(
        name,
        handler.as_ref().unchecked_ref(),
        &options,
    )?;
    // Each listener lives for the lifetime of this server-rendered page.
    handler.forget();
    Ok(())
}

fn child(node: &Element, selector: &str) -> Result<Element, JsValue> {
    node.query_selector(selector)?
        .ok_or_else(|| format!("Missing chart element {selector}").into())
}

fn children(node: &Element, selector: &str) -> Result<Vec<Element>, JsValue> {
    let nodes = node.query_selector_all(selector)?;
    Ok((0..nodes.length())
        .filter_map(|i| nodes.item(i)?.dyn_into().ok())
        .collect())
}

fn attr(node: &Element, name: &str) -> String {
    node.get_attribute(name).unwrap_or_default()
}

fn number(node: &Element, name: &str) -> f64 {
    attr(node, name)
        .trim_end_matches('%')
        .parse()
        .unwrap_or_default()
}

fn set(node: &Element, name: &str, value: impl ToString) {
    let _ = node.set_attribute(name, &value.to_string());
}

fn percent(node: &Element, name: &str, value: f64) {
    set(node, name, format!("{value:.6}%"));
}

fn hidden(node: &Element, hide: bool) {
    if hide {
        set(node, "hidden", "");
    } else {
        let _ = node.remove_attribute("hidden");
    }
}

fn display(node: &Element, show: bool) {
    set(node, "display", if show { "inline" } else { "none" });
}

fn visibility(node: &Element, show: bool) {
    set(node, "visibility", if show { "visible" } else { "hidden" });
}

fn document(node: &Element) -> Result<Document, JsValue> {
    node.owner_document()
        .ok_or_else(|| "Missing owner document".into())
}

fn decimal(value: f64) -> String {
    format!("{value:.2}").replace('.', ",")
}
