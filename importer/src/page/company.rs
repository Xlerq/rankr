use crate::scorecard::CompanyCard;

use super::{
    card_decimal, document, escape, fundamentals::render_fundamental, render_result, score,
};

fn company_header(card: &CompanyCard) -> String {
    format!(
        r#"<a class="back" href="/">Ranking</a>
<header class="page-heading company-heading"><div><p class="eyebrow">Karta wyników</p><h1 class="company-name">{}</h1><p class="sector">{}</p></div>
</header>"#,
        escape(&card.scores.row.code),
        escape(&card.scores.row.gics_sector)
    )
}

fn view_links(code: &str) -> String {
    let code = escape(code);
    format!(
        "<nav class=\"view-links\" aria-label=\"Analizy spółki\"><a href=\"/sezonowosc?spolka={code}\">Sezonowość</a><a href=\"/historia?spolka={code}\">Historia punktów</a><a href=\"/shorty\">Shorty KNF</a></nav>"
    )
}

pub(super) fn render_company(card: &CompanyCard) -> String {
    let mut body = company_header(card);
    body.push_str(&view_links(&card.scores.row.code));
    body.push_str(&format!(
        "<div class=\"total\"><span>Wynik</span><div class=\"final-score\">{}</div></div>",
        render_result(&card.scores.row, true)
    ));
    body.push_str(&band(
        "01",
        "Fundament",
        card.scores.row.fundamental_score,
        &render_fundamental(card),
        None,
    ));
    body.push_str(&band(
        "02",
        "Technika",
        card.scores.row.technical_score,
        &render_technical(card),
        None,
    ));
    body.push_str(&band(
        "03",
        "Sentyment",
        card.scores.row.sentiment_score,
        &render_sentiment(card),
        Some((
            "sentiment",
            "Porównuje sumę ujawnionych krótkich pozycji z bieżącego i poprzedniego tygodnia. Spadek sumy daje +1, wzrost daje −1, a brak zmiany daje 0. Data wskazuje moment odczytu rejestru.",
        )),
    ));
    document(&format!("{} — wyniki", card.scores.row.code), &body)
}

fn band(
    number: &str,
    title: &str,
    points: Option<i8>,
    components: &str,
    help: Option<(&str, &str)>,
) -> String {
    let help = help
        .map(|(key, text)| metric_help(key, title, text))
        .unwrap_or_default();
    format!(
        r#"<section class="band"><header class="band-heading"><span class="band-number">{number}</span>
<div class="metric-title"><h2>{title}</h2>{help}</div>{}</header><div class="components">{components}</div></section>"#,
        score(points, true)
    )
}

fn metric_help(key: &str, title: &str, text: &str) -> String {
    format!(
        r#"<span class="metric-help"><button class="metric-help-button" type="button" aria-label="{} — objaśnienie" aria-describedby="help-{key}"><span aria-hidden="true">i</span></button><span class="metric-tooltip" role="tooltip" id="help-{key}">{}</span></span>"#,
        escape(title),
        escape(text),
    )
}

pub(super) fn card_metric(
    (key, title, help): (&str, &str, &str),
    points: String,
    details: &str,
) -> String {
    format!(
        r#"<article class="metric" data-metric="{key}"><div class="metric-heading"><div class="metric-title"><h3>{title}</h3>{}</div>{points}</div>{details}</article>"#,
        metric_help(key, title, help),
    )
}

fn render_technical(card: &CompanyCard) -> String {
    let Some(technical) = &card.scores.technical else {
        return String::new();
    };
    let explanation = &technical.explanation;
    let mut body = String::new();
    if technical.stale {
        body.push_str(r#"<p class="missing">Ostatnia sesja jest starsza niż 10 dni. Ocena techniczna jest niedostępna.</p>"#);
    }
    body.push_str(&card_metric(
        (
            "seasonality_points",
            "Sezonowość",
            "Średnia zmiana ceny w tym samym miesiącu w poprzednich latach. Liczba lat mówi, ile zakończonych miesięcy weszło do obliczenia.",
        ),
        score(technical.seasonality_points.filter(|_| !technical.stale), true),
        &format!(
            "<dl>{}</dl>",
            [
                datum("Średni zwrot R", &card_decimal(explanation.r, true)),
                datum("Liczba lat", &explanation.years.to_string()),
            ]
            .concat()
        ),
    ));
    body.push_str(&card_metric(
        (
            "trend_points",
            "Trend SMA200",
            "SMA200 to średnia cen zamknięcia z ostatnich 200 sesji. Odchylenie pokazuje, jak daleko od tej średniej leży ostatnia cena zamknięcia.",
        ),
        score((!technical.stale).then_some(technical.trend_points), true),
        &format!("<dl>{}</dl>", [
            datum("Ostatnie zamknięcie", &card_decimal(explanation.close, false)),
            datum("Data ostatniej sesji", &explanation.last_session.map(|date| date.format("%d.%m.%Y").to_string()).unwrap_or_default()),
            datum("SMA200", &card_decimal(explanation.sma200, false)),
            datum("Odchylenie d", &card_decimal(explanation.d, true)),
        ]
        .concat()),
    ));
    body
}

fn render_sentiment(card: &CompanyCard) -> String {
    let mut body = String::from("<dl class=\"short-totals\">");
    for (label, snapshot) in [
        ("Suma bieżącego tygodnia", &card.scores.newer_shorts),
        ("Suma poprzedniego tygodnia", &card.scores.older_shorts),
    ] {
        let value = snapshot
            .as_ref()
            .map(|snapshot| {
                format!(
                    "{}%",
                    card_decimal(Some(crate::sentiment::total(snapshot)), false)
                )
            })
            .unwrap_or_default();
        body.push_str(&datum(label, &value));
        if let Some(snapshot) = snapshot {
            body.push_str(&datum(
                "Data odczytu UTC",
                &snapshot.fetched_at.format("%d.%m.%Y, %H:%M").to_string(),
            ));
        }
    }
    body.push_str("</dl>");
    body
}

pub(super) fn datum(label: &str, value: &str) -> String {
    format!(
        "<div><dt>{}</dt><dd>{}</dd></div>",
        escape(label),
        escape(value)
    )
}
