use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;

use super::{decimal, document, escape, global_links, page_heading};
use crate::weekly_shorts::KnfBoard;

pub(super) fn render_shorts(board: &KnfBoard, as_of: NaiveDate) -> String {
    let mut body = page_heading("Shorty KNF");
    body.push_str(&global_links("/shorty", None));
    body.push_str(r#"<section class="knf-guide" aria-label="Jak czytać dane KNF">
<div><h2>Co oznaczają liczby?</h2><p>To suma ujawnionych pozycji krótkich netto posiadaczy, w procentach wyemitowanego kapitału spółki. Źródło: <a href="https://rss.knf.gov.pl/rss_pub/">rejestr KNF</a>. To publiczne wpisy, a nie wszystkie shorty ani opinie wszystkich inwestorów.</p></div>
<div><h2>Punkt sentymentu: tydzień do tygodnia</h2><p>Porównujemy ostatni odczyt bieżącego tygodnia ISO z ostatnim odczytem poprzedniego tygodnia. Spadek sumy daje +1, wzrost −1, brak zmiany 0. Ocena wymaga odczytu z obu tygodni.</p></div>
<div><h2>Jak czytać zmianę?</h2><p>Delta w p.p. to różnica między sumami. Zmiana w % odnosi tę różnicę do poprzedniego tygodnia. Kreska oznacza brak danych lub zmiany procentowej przy sumie bazowej 0%. Bieżący tydzień jest w toku.</p></div>
</section>"#);
    if board.weeks.is_empty() {
        body.push_str("<p class=\"missing\">brak zapisanych odczytów rejestru</p>");
    } else {
        render_weekly_comparison(&mut body, board, as_of);
        render_weekly_history(&mut body, board);
    }
    document("Shorty KNF", &body)
}

fn render_weekly_history(body: &mut String, board: &KnfBoard) {
    body.push_str("<details class=\"knf-history\"><summary>Historia tygodniowa</summary><div class=\"table-panel\"><table class=\"knf-board\" aria-label=\"Historia tygodniowych sum w procentach\"><thead><tr><th class=\"company-column\" scope=\"col\">Spółka</th>");
    for week in &board.weeks {
        let end = week
            .checked_add_signed(chrono::Duration::days(6))
            .unwrap_or(*week);
        body.push_str(&format!(
            "<th class=\"weekly-heading\" scope=\"col\" title=\"{week} — {end}\">{}-W{:02}</th>",
            week.iso_week().year(),
            week.iso_week().week()
        ));
    }
    body.push_str("</tr></thead><tbody>");
    for row in &board.rows {
        let code = escape(&row.code);
        body.push_str(&format!("<tr data-code=\"{code}\"><th scope=\"row\"><a class=\"company-name\" href=\"/{code}\">{code}</a></th>"));
        for week in &board.weeks {
            let observation = row.weekly.get(week);
            let title = observation
                .map(|observation| {
                    format!(
                        "Ostatni odczyt: {} UTC",
                        observation.fetched_at.format("%Y-%m-%d %H:%M")
                    )
                })
                .unwrap_or_else(|| "Brak zapisanego odczytu".into());
            body.push_str(&format!(
                "<td class=\"weekly-total\" title=\"{title}\">{}</td>",
                decimal(observation.map(|observation| observation.total), false)
            ));
        }
        body.push_str("</tr>");
    }
    body.push_str("</tbody></table></div></details>");
}

fn render_weekly_comparison(body: &mut String, board: &KnfBoard, as_of: NaiveDate) {
    let current = crate::sentiment::week_start(as_of);
    let previous = current.checked_sub_signed(chrono::Duration::days(7));
    body.push_str("<div class=\"table-panel\"><table class=\"knf-board knf-comparison\" aria-label=\"Zmiana ujawnionych shortów tydzień do tygodnia\"><thead><tr><th class=\"company-column\" scope=\"col\">Spółka</th>");
    for (heading, week) in [
        ("Poprzedni tydzień", previous),
        ("Bieżący tydzień", Some(current)),
    ] {
        let date = week
            .map(|week| week.format("%G-W%V · %d.%m").to_string())
            .unwrap_or_default();
        body.push_str(&format!(
            "<th scope=\"col\">{heading}<small>{date}</small></th>"
        ));
    }
    body.push_str("<th scope=\"col\">Delta <small>p.p.</small></th><th scope=\"col\">Zmiana <small>%</small></th><th scope=\"col\">Ocena</th></tr></thead><tbody>");
    for row in &board.rows {
        let previous_total = row
            .change
            .as_ref()
            .map(|change| change.previous_total)
            .or_else(|| {
                previous
                    .and_then(|week| row.weekly.get(&week))
                    .map(|reading| reading.total)
            });
        let current_total = row.weekly.get(&current).map(|reading| reading.total);
        let absolute = row.change.as_ref().map(|change| change.absolute);
        let relative = row
            .change
            .as_ref()
            .and_then(|change| change.relative)
            .and_then(|relative| relative.checked_mul(Decimal::from(100)));
        let total = |value: Option<Decimal>| {
            value
                .map(|value| format!("{}%", decimal(Some(value), false).replace('.', ",")))
                .unwrap_or_else(|| "—".into())
        };
        let code = escape(&row.code);
        let sentiment = row.sentiment_score.map(Decimal::from);
        body.push_str(&format!(
            "<tr data-code=\"{code}\"><th scope=\"row\"><a class=\"company-name\" href=\"/{code}\">{code}</a></th><td>{}</td><td>{}</td><td class=\"knf-delta\">{}</td><td class=\"knf-relative\">{}</td><td class=\"sentiment-point\">{}</td></tr>",
            total(previous_total), total(current_total),
            signed_change(absolute, " p.p."), signed_change(relative, "%"), signed_change(sentiment, ""),
        ));
    }
    body.push_str("</tbody></table></div>");
}

fn signed_change(value: Option<Decimal>, suffix: &str) -> String {
    let Some(value) = value else {
        return "<span class=\"knf-unavailable\" aria-label=\"brak porównania\">—</span>".into();
    };
    let value = value.round_dp(2);
    let (class, sign) = match value.cmp(&Decimal::ZERO) {
        std::cmp::Ordering::Greater => ("positive", "+"),
        std::cmp::Ordering::Less => ("negative", "−"),
        std::cmp::Ordering::Equal => ("neutral", ""),
    };
    let magnitude = if suffix.is_empty() {
        value.abs().normalize().to_string()
    } else {
        format!("{:.2}", value.abs()).replace('.', ",")
    };
    format!("<span class=\"knf-value {class}\">{sign}{magnitude}{suffix}</span>")
}
