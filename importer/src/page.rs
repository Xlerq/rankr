//! Local, server-rendered ranking and company scorecard.

use std::{fmt::Display, path::PathBuf, sync::Arc};

use axum::{
    Router,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{Html, IntoResponse},
    routing::get,
};
use chrono::{Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;

use crate::{
    company_archive::{ArchiveIndex, RECALCULATED_SCORES},
    ranking::{RankingRow, archive_index, rank_index},
    scorecard::{self, CompanyCard},
};

#[derive(Clone)]
struct PageState {
    archives: Arc<ArchiveIndex>,
    company_codes: Arc<Vec<String>>,
    archive_date: Option<NaiveDate>,
}

impl PageState {
    fn as_of(&self) -> NaiveDate {
        self.archive_date.unwrap_or_else(|| Utc::now().date_naive())
    }
}

fn router(archives: ArchiveIndex, archive_date: Option<NaiveDate>) -> Router {
    let archives = Arc::new(archives);
    let company_codes = Arc::new(archives.classifications.keys().cloned().collect());
    Router::new()
        .route("/", get(index))
        .route("/{code}", get(company))
        .route("/sezonowosc", get(seasonality))
        .route("/historia", get(history))
        .route("/shorty", get(shorts))
        .route("/assets/chart-ui.js", get(chart_ui_loader))
        .route("/assets/rankr_chart_ui.js", get(chart_ui_bindings))
        .route("/assets/rankr_chart_ui_bg.wasm", get(chart_ui_wasm))
        .with_state(PageState {
            archives,
            company_codes,
            archive_date,
        })
}

const CHART_UI: &str = r#"<script type="module" src="/assets/chart-ui.js"></script>"#;

async fn chart_ui_loader() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript")],
        "import init from './rankr_chart_ui.js'; await init();",
    )
}

async fn chart_ui_bindings() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript")],
        include_str!("../assets/rankr_chart_ui.js"),
    )
}

async fn chart_ui_wasm() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "application/wasm")],
        include_bytes!("../assets/rankr_chart_ui_bg.wasm").as_slice(),
    )
}

pub(crate) async fn prepare_app(directory: PathBuf, offline: bool) -> std::io::Result<Router> {
    let (archives, latest_date) = tokio::task::spawn_blocking(move || {
        let (mut archives, mut rankings) = ArchiveIndex::scan(&directory)?;
        if !offline {
            match archive_index(&directory, &archives, Utc::now()) {
                Ok(Some(path)) => {
                    eprintln!("Ranking saved: {}", path.display());
                    rankings.push(path);
                }
                Ok(None) => eprintln!("No ranking data to archive"),
                Err(error) => eprintln!("Ranking history error: {error:#}"),
            }
        }
        let latest_date = archives.load_scores(rankings, Some(RECALCULATED_SCORES));
        Ok::<_, std::io::Error>((archives, latest_date))
    })
    .await??;
    let archive_date = if offline {
        Some(
            latest_date
                .ok_or_else(|| std::io::Error::other("offline mode requires ranking history"))?,
        )
    } else {
        None
    };
    Ok(router(archives, archive_date))
}

pub async fn serve(directory: PathBuf, offline: bool) -> std::io::Result<()> {
    let app = prepare_app(directory, offline).await?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    eprintln!("rankr: http://127.0.0.1:3000/");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn index(State(state): State<PageState>) -> Result<Html<String>, (StatusCode, &'static str)> {
    let archive_date = state.archive_date;
    let as_of = state.as_of();
    let ranking = tokio::task::spawn_blocking(move || rank_index(&state.archives, as_of))
        .await
        .map_err(server_error)?;
    for skipped in &ranking.skipped {
        eprintln!(
            "Skipped {}: {}",
            skipped.source_file.display(),
            skipped.reason
        );
    }
    Ok(Html(render(&ranking.rows, archive_date)))
}

async fn company_data(
    state: PageState,
    code: String,
) -> Result<(CompanyCard, NaiveDate), (StatusCode, &'static str)> {
    let as_of = state.as_of();
    let card = tokio::task::spawn_blocking(move || scorecard::load(&state.archives, &code, as_of))
        .await
        .map_err(server_error)?
        .ok_or((
            StatusCode::NOT_FOUND,
            "Nie znaleziono spółki o podanym kodzie.",
        ))?;
    Ok((card, as_of))
}

async fn company(
    State(state): State<PageState>,
    Path(code): Path<String>,
) -> Result<Html<String>, (StatusCode, &'static str)> {
    let (card, _) = company_data(state, code).await?;
    Ok(Html(render_company(&card)))
}

#[derive(Deserialize)]
struct CompanyQuery {
    spolka: Option<String>,
}

fn selected_code(
    state: &PageState,
    company: Option<String>,
) -> Result<String, (StatusCode, &'static str)> {
    let code = company
        .filter(|code| !code.trim().is_empty())
        .map(|code| code.trim().to_ascii_uppercase())
        .or_else(|| {
            state
                .company_codes
                .iter()
                .find(|code| {
                    state
                        .archives
                        .company(code)
                        .is_some_and(|files| !files.histories.is_empty())
                })
                .cloned()
        })
        .or_else(|| state.company_codes.first().cloned())
        .ok_or_else(|| server_error("Brak mapy spółek"))?;
    if !state.company_codes.contains(&code) {
        return Err((
            StatusCode::NOT_FOUND,
            "Nie znaleziono spółki o podanym kodzie.",
        ));
    }
    Ok(code)
}

async fn history(
    State(state): State<PageState>,
    Query(query): Query<CompanyQuery>,
) -> Result<Html<String>, (StatusCode, &'static str)> {
    let code = selected_code(&state, query.spolka)?;
    let codes = state.company_codes.clone();
    let (card, _) = company_data(state, code).await?;
    Ok(Html(render_chart(&card, &codes)))
}

async fn seasonality(
    State(state): State<PageState>,
    Query(query): Query<CompanyQuery>,
) -> Result<Html<String>, (StatusCode, &'static str)> {
    let code = selected_code(&state, query.spolka)?;
    let codes = state.company_codes.clone();
    let (card, as_of) = company_data(state, code).await?;
    Ok(Html(
        render_seasonality(&card, as_of, &codes).map_err(server_error)?,
    ))
}

async fn shorts(
    State(state): State<PageState>,
) -> Result<Html<String>, (StatusCode, &'static str)> {
    let as_of = state.as_of();
    let board = tokio::task::spawn_blocking(move || {
        crate::weekly_shorts::board(&state.archives, &state.company_codes, as_of)
    })
    .await
    .map_err(server_error)?;
    Ok(Html(render_shorts(&board, as_of)))
}

fn server_error(error: impl Display) -> (StatusCode, &'static str) {
    eprintln!("Ranking error: {error}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "Nie udało się odczytać danych rankingu.",
    )
}

fn document(title: &str, body: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="pl"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{} — rankr</title><style>{}</style></head>
<body><main><nav><a class="brand" href="/">rankr<span>.</span></a></nav>
{body}
</main></body></html>"#,
        escape(title),
        include_str!("page.css")
    )
}

fn render(rows: &[RankingRow], archive_date: Option<NaiveDate>) -> String {
    let archive = archive_date
        .map(|date| format!(r#"<p class="view-guide">Data rankingu · {date} UTC</p>"#))
        .unwrap_or_default();
    let guide = if rows.iter().any(|row| row.sentiment_score.is_none()) {
        r#"<p class="view-guide">Sentyment wymaga odczytów KNF z bieżącego i poprzedniego tygodnia ISO. Gdy brakuje odczytu, wynik wstępny obejmuje fundament i technikę. Pełne wyniki są wyświetlane najpierw.</p>"#
    } else {
        ""
    };
    let mut body = String::new();
    for row in rows {
        body.push_str(&format!(
            r#"<tr><th scope="row"><a class="row-link company-name" href="/{}">{}</a></th>
<td class="sector">{}</td><td>{}</td><td>{}</td><td>{}</td><td class="final-score">{}</td></tr>"#,
            escape(&row.code),
            escape(&row.code),
            escape(&row.gics_sector),
            score(row.fundamental_score, false),
            score(row.technical_score, false),
            score(row.sentiment_score, false),
            render_result(row, false)
        ));
    }
    if rows.is_empty() {
        body.push_str(
            "<tr><td colspan=\"6\" class=\"empty\">Brak zapisanych danych spółek.</td></tr>",
        );
    }
    document(
        "Ranking spółek GPW",
        &format!(
            r#"
<header class="page-heading"><h1>Ranking spółek</h1></header>
{buttons}{archive}{guide}<div class="table-panel"><table class="ranking"><thead><tr>
<th scope="col">Spółka</th><th scope="col">Sektor</th><th scope="col">Fundament</th><th scope="col">Technika</th><th scope="col">Sentyment</th><th scope="col">Wynik</th>
</tr></thead><tbody>{body}</tbody></table></div>"#,
            buttons = global_links("", None)
        ),
    )
}

fn company_header(card: &CompanyCard) -> String {
    format!(
        r#"<a class="back" href="/">Ranking</a>
<header class="page-heading company-heading"><div><p class="eyebrow">Karta wyników</p><h1 class="company-name">{}</h1><p class="sector">{}</p></div>
</header>"#,
        escape(&card.scores.row.code),
        escape(&card.scores.row.gics_sector)
    )
}

fn global_links(current: &str, company: Option<&str>) -> String {
    let mut links = String::from("<nav class=\"page-buttons\" aria-label=\"Analizy\">");
    for (view, path) in [
        ("Sezonowość", "/sezonowosc"),
        ("Historia punktów", "/historia"),
        ("Shorty KNF", "/shorty"),
    ] {
        let active = if current == path {
            " aria-current=\"page\""
        } else {
            ""
        };
        let query = company
            .filter(|_| matches!(path, "/sezonowosc" | "/historia"))
            .map(|code| format!("?spolka={}", escape(code)))
            .unwrap_or_default();
        links.push_str(&format!("<a href=\"{path}{query}\"{active}>{view}</a>"));
    }
    links.push_str("</nav>");
    links
}

fn view_links(code: &str) -> String {
    let code = escape(code);
    format!(
        "<nav class=\"view-links\" aria-label=\"Analizy spółki\"><a href=\"/sezonowosc?spolka={code}\">Sezonowość</a><a href=\"/historia?spolka={code}\">Historia punktów</a><a href=\"/shorty\">Shorty KNF</a></nav>"
    )
}

fn page_heading(title: &str) -> String {
    format!(
        "<a class=\"back\" href=\"/\">Ranking</a><header class=\"page-heading\"><h1>{title}</h1></header>"
    )
}

fn company_selector(action: &str, selected: &str, codes: &[String]) -> String {
    let mut html = format!(
        "<form class=\"company-selector\" action=\"{action}\" method=\"get\"><label for=\"company\">Spółka</label><select id=\"company\" name=\"spolka\">"
    );
    for code in codes {
        let option = if code == selected { " selected" } else { "" };
        html.push_str(&format!(
            "<option value=\"{}\"{option}>{}</option>",
            escape(code),
            escape(code)
        ));
    }
    html.push_str("</select><button type=\"submit\">Pokaż</button></form>");
    html
}

fn render_result(row: &RankingRow, with_arrow: bool) -> String {
    if let Some(provisional) = row.provisional_score() {
        return format!(
            r#"{}<small class="provisional-label">wstępny</small>"#,
            score(Some(provisional), false)
        );
    }
    score(row.final_score, with_arrow)
}

fn render_company(card: &CompanyCard) -> String {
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

fn render_chart(card: &CompanyCard, codes: &[String]) -> String {
    let mut body = page_heading("Historia punktów");
    body.push_str(&global_links("/historia", Some(&card.scores.row.code)));
    body.push_str(&company_selector("/historia", &card.scores.row.code, codes));
    body.push_str("<p class=\"view-guide\">Domyślnie widzisz trzy ostatnie miesiące dostępnych danych. Kursor pokazuje cenę i datę sesji. Przeciągnij wykres, aby go przesunąć. Ctrl + kółko myszy zmienia powiększenie.</p>");
    body.push_str("<p class=\"view-guide\">Wyniki są liczone według obecnych zasad. Pełny kolor oznacza wynik oryginalny z dnia oceny, przygaszony kolor oznacza wynik odtworzony. Kreska oznacza zero. Brak znaku oznacza brak pełnego wyniku.</p>");
    body.push_str(&crate::charts::render(
        &card.candles,
        &card.currency,
        &card.saved_scores,
    ));
    body.push_str(CHART_UI);
    document(
        &format!("{} — historia punktów", card.scores.row.code),
        &body,
    )
}

fn render_seasonality(
    card: &CompanyCard,
    as_of: NaiveDate,
    codes: &[String],
) -> Result<String, crate::technical::TechnicalError> {
    let mut body = page_heading("Sezonowość");
    body.push_str(&global_links("/sezonowosc", Some(&card.scores.row.code)));
    body.push_str(&company_selector(
        "/sezonowosc",
        &card.scores.row.code,
        codes,
    ));
    body.push_str("<p class=\"view-guide\">Duża liczba to średni zwrot tego miesiąca w zakończonych latach: od ostatniej sesji poprzedniego miesiąca do ostatniej sesji tego miesiąca, z cen skorygowanych, gdy są dostępne. Linie zaczynają od 0% w pierwszej sesji miesiąca; średnie z 5 i 10 lat pojawiają się tylko przy wystarczającej historii.</p>");
    if card.closes.is_empty() {
        body.push_str("<p class=\"missing\">Brak historii cen.</p>");
    } else {
        let data = crate::seasonality::calculate(&card.closes, as_of)?;
        body.push_str(&format!("<div class=\"season-summary\"><h2>{} {} · średni zwrot</h2><strong>{}</strong><span>{}</span></div>", crate::seasonality::month_name(as_of.month()), as_of.year(), decimal(data.mean, true), years_label(data.years)));
        body.push_str(&crate::charts::render_seasonality(&data, as_of.year()));
        body.push_str(CHART_UI);
    }
    Ok(document(
        &format!("{} — sezonowość", card.scores.row.code),
        &body,
    ))
}

fn years_label(years: usize) -> String {
    let noun = match years {
        1 => "rok",
        n if matches!(n % 10, 2..=4) && !matches!(n % 100, 12..=14) => "lata",
        _ => "lat",
    };
    format!("{years} {noun}")
}

fn render_shorts(board: &crate::weekly_shorts::KnfBoard, as_of: NaiveDate) -> String {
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
        body.push_str("<details class=\"knf-history\"><summary>Historia tygodniowa</summary><div class=\"table-panel\"><table class=\"knf-board\" aria-label=\"Historia tygodniowych sum w procentach\"><thead><tr><th class=\"company-column\" scope=\"col\">Spółka</th>");
        for week in &board.weeks {
            let end = week
                .checked_add_signed(chrono::Duration::days(6))
                .unwrap_or(*week);
            body.push_str(&format!("<th class=\"weekly-heading\" scope=\"col\" title=\"{week} — {end}\">{}-W{:02}</th>", week.iso_week().year(), week.iso_week().week()));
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
    document("Shorty KNF", &body)
}

fn render_weekly_comparison(
    body: &mut String,
    board: &crate::weekly_shorts::KnfBoard,
    as_of: NaiveDate,
) {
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

fn card_metric((key, title, help): (&str, &str, &str), points: String, details: &str) -> String {
    format!(
        r#"<article class="metric" data-metric="{key}"><div class="metric-heading"><div class="metric-title"><h3>{title}</h3>{}</div>{points}</div>{details}</article>"#,
        metric_help(key, title, help),
    )
}

fn fundamental_metric_points(points: Option<i8>) -> String {
    let (class, label) = match points {
        Some(1) => ("positive", "+1"),
        Some(0) => ("neutral", "0"),
        Some(-1) => ("negative", "−1"),
        _ => return score(points, true),
    };
    format!("<span class=\"score {class}\">{label}</span>")
}

fn fundamental_metric(
    heading: (&str, &str, &str),
    points: Option<i8>,
    amounts: &str,
    comparison: &str,
) -> String {
    let amounts = if amounts.is_empty() {
        String::new()
    } else {
        format!(r#"<dl class="fundamental-inputs">{amounts}</dl>"#)
    };
    card_metric(
        heading,
        fundamental_metric_points(points),
        &format!(
            r#"<div class="fundamental-values">{amounts}<dl class="fundamental-comparison">{comparison}</dl></div>"#
        ),
    )
}

fn render_fundamental(card: &CompanyCard) -> String {
    if card.scores.is_bank {
        return card
            .scores
            .bank
            .as_ref()
            .map(render_bank_fundamental)
            .unwrap_or_default();
    }
    let Some((p, snapshot)) = &card.scores.fundamental else {
        return String::new();
    };
    let [
        net_margin_benchmark,
        operating_margin_benchmark,
        equity_benchmark,
        debt_benchmark,
        cash_flow_benchmark,
    ] = p.benchmarks.unwrap_or([None; 5]);
    let f = &snapshot.fundamentals;
    let unit = format!("{} × {}", f.currency, f.unit_multiplier);
    let non_financial = card.scores.row.gics_sector != "Financials";
    let mut body = String::new();
    if let Some([net, operating]) = &p.asset_returns {
        body.push_str(&metric(
            (
                "net_return_on_assets",
                "Zysk netto do aktywów",
                "Zysk netto przypisany jednostce dominującej w relacji do aktywów na koniec okresu. Wynik narastający przeliczono na skalę roczną.",
            ),
            net.points,
            net.value,
            net.benchmark,
            true,
            &unit,
            &[("Zysk netto", f.net_income_parent), ("Aktywa", f.assets)],
        ));
        body.push_str(&metric(
            (
                "operating_return_on_assets",
                "Wynik operacyjny do aktywów",
                "Wynik operacyjny w relacji do aktywów na koniec okresu. Wynik narastający przeliczono na skalę roczną.",
            ),
            operating.points,
            operating.value,
            operating.benchmark,
            true,
            &unit,
            &[("Wynik operacyjny", f.operating_profit), ("Aktywa", f.assets)],
        ));
    }
    if non_financial {
        body.push_str(&metric(
            (
                "net_margin",
                "Marża netto",
                "Pokazuje, ile z każdych 100 zł przychodów zostaje spółce jako zysk po kosztach i podatkach.",
            ),
            p.net_margin_points,
            p.ratios.net_margin,
            net_margin_benchmark,
            true,
            &unit,
            &[
                ("Zysk netto", f.net_income_parent),
                ("Przychody", f.revenue),
            ],
        ));
        if let Some(history) = &card.historical_net_margin {
            let release_note = if card.is_game_publisher {
                " Bieżąca marża może się zmieniać wraz z cyklem premier."
            } else {
                ""
            };
            body.push_str(&format!(
                r#"<p class="view-guide">Mediana marży netto spółki z lat {}–{} wynosi {}.{release_note}</p>"#,
                history.first_year,
                history.last_year,
                card_decimal(Some(history.median), true),
            ));
        }
        body.push_str(&metric(
            (
                "operating_margin",
                "Marża operacyjna",
                "Pokazuje, ile z każdych 100 zł przychodów zostaje po kosztach działalności operacyjnej, przed odsetkami i podatkiem dochodowym.",
            ),
            p.operating_margin_points,
            p.ratios.operating_margin,
            operating_margin_benchmark,
            true,
            &unit,
            &[
                ("Zysk operacyjny", f.operating_profit),
                ("Przychody", f.revenue),
            ],
        ));
    }
    body.push_str(&metric(
        (
            "equity_ratio",
            "Kapitał",
            "Udział kapitału własnego w aktywach. Pokazuje, jaka część majątku spółki jest finansowana kapitałem własnym.",
        ),
        p.equity_ratio_points,
        p.ratios.equity_ratio,
        equity_benchmark,
        true,
        &unit,
        &[
            ("Kapitał własny", f.equity_parent),
            ("Aktywa", f.assets),
        ],
    ));
    if non_financial {
        body.push_str(&metric(
            (
                "debt_to_equity",
                "Dług",
                "Suma zobowiązań długo- i krótkoterminowych podzielona przez kapitał własny. Ujemny wynik daje −1 pkt.",
            ),
            p.debt_to_equity_points,
            p.ratios.debt_to_equity,
            debt_benchmark,
            false,
            &unit,
            &[
                ("Zobowiązania długoterminowe", f.long_term_liabilities),
                ("Zobowiązania krótkoterminowe", f.short_term_liabilities),
                ("Kapitał własny", f.equity_parent),
            ],
        ));
    }
    if non_financial || p.asset_returns.is_some() {
        body.push_str(&metric(
            (
                "ocf_to_net_income",
                "Gotówka",
                "Porównuje gotówkę wypracowaną w działalności operacyjnej z wykazanym zyskiem netto. Wynik 1 oznacza 1 zł gotówki na 1 zł zysku.",
            ),
            p.ocf_to_net_income_points,
            p.ratios.ocf_to_net_income,
            cash_flow_benchmark,
            false,
            &unit,
            &[
                ("Przepływy operacyjne", f.operating_cash_flow),
                ("Zysk netto", f.net_income_parent),
            ],
        ));
    }
    body
}

fn render_bank_fundamental(bank: &crate::bank_fundamentals::BankPoints) -> String {
    let report = &bank.report;
    let labels = [
        (
            "roe_ttm",
            "Zwrot z kapitału (ROE)",
            "Ile zysku bank wypracował w ciągu ostatnich 12 miesięcy na każde 100 zł średniego kapitału własnego.",
        ),
        (
            "npl",
            "Kredyty niepracujące (NPL)",
            "Pokazuje, ile z każdych 100 zł pożyczonych przez bank przypada na kredyty z poważnymi problemami ze spłatą.",
        ),
        (
            "cet1_headroom",
            "Nadwyżka kapitału CET1",
            "CET1 to podstawowy kapitał banku służący do pokrywania strat. Nadwyżka pokazuje, o ile punktów procentowych wskaźnik CET1 przekracza wymagane minimum.",
        ),
        (
            "cost_income",
            "Koszty do dochodów (C/I)",
            "Ile z każdych 100 zł dochodu banku pochłaniają koszty działania. Niższa wartość oznacza, że bank wydaje mniejszą część dochodów na bieżącą działalność.",
        ),
    ];
    let percent = |value: Decimal| format!("{}%", card_decimal(Some(value), false));
    let amount = |value: Decimal| format!("{} mln PLN", card_decimal(Some(value), false));
    let mut body = String::new();
    for (index, (heading, metric)) in labels.into_iter().zip(bank.metrics).enumerate() {
        let value = |value| {
            if index == 2 {
                format!("{} p.p.", card_decimal(Some(value), false))
            } else {
                percent(value)
            }
        };
        let label = if bank.uses_gics_benchmarks {
            "Mediana w branży"
        } else {
            "Mediana banków"
        };
        let comparison = [
            datum("Wskaźnik", &value(metric.value_pct)),
            datum(
                label,
                &metric
                    .benchmark
                    .map(|b| value(b.median))
                    .unwrap_or_default(),
            ),
        ]
        .concat();
        let amounts = match index {
            0 => [
                datum(
                    "Zysk netto za 12 miesięcy",
                    &amount(report.net_income_ttm_pln_m),
                ),
                datum("Kapitał na koniec kwartału", &amount(report.equity_pln_m)),
                datum(
                    "Kapitał rok wcześniej",
                    &amount(report.equity_year_ago_pln_m),
                ),
            ]
            .concat(),
            2 => [
                datum("CET1", &percent(report.cet1_pct)),
                datum("Wymóg CET1", &percent(report.required_cet1_pct)),
            ]
            .concat(),
            _ => String::new(),
        };
        body.push_str(&fundamental_metric(
            heading,
            metric.points,
            &amounts,
            &comparison,
        ));
    }
    body
}

fn metric(
    heading: (&str, &str, &str),
    points: Option<i8>,
    ratio: Option<Decimal>,
    benchmark: Option<crate::gics_norms::Benchmark>,
    percent: bool,
    unit: &str,
    amounts: &[(&str, Option<Decimal>)],
) -> String {
    let mut inputs = String::new();
    for (label, value) in amounts {
        inputs.push_str(&datum(
            &format!("{label} ({unit})"),
            &card_decimal(*value, false),
        ));
    }
    let mut comparison = datum("Wskaźnik", &card_decimal(ratio, percent));
    if let Some(benchmark) = benchmark {
        let places = if percent { 2 } else { 4 };
        let median = format_decimal(Some(benchmark.median), percent, places).replace('.', ",");
        comparison.push_str(&datum("Mediana w branży", &median));
    } else if points.is_some() {
        comparison.push_str(&datum("Punkt odniesienia", "Progi stałe"));
    } else if ratio.is_some() {
        comparison.push_str(&datum("Mediana w branży", ""));
    }
    fundamental_metric(heading, points, &inputs, &comparison)
}

fn render_technical(card: &CompanyCard) -> String {
    let Some(t) = &card.scores.technical else {
        return String::new();
    };
    let e = &t.explanation;
    let mut body = String::new();
    if t.stale {
        body.push_str(r#"<p class="missing">Ostatnia sesja jest starsza niż 10 dni. Ocena techniczna jest niedostępna.</p>"#);
    }
    body.push_str(&card_metric(
        (
            "seasonality_points",
            "Sezonowość",
            "Średnia zmiana ceny w tym samym miesiącu w poprzednich latach. Liczba lat mówi, ile zakończonych miesięcy weszło do obliczenia.",
        ),
        score(t.seasonality_points.filter(|_| !t.stale), true),
        &format!(
            r#"<dl>{}</dl>"#,
            [
                datum("Średni zwrot R", &card_decimal(e.r, true)),
                datum("Liczba lat", &e.years.to_string()),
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
        score((!t.stale).then_some(t.trend_points), true),
        &format!(r#"<dl>{}</dl>"#, [
            datum("Ostatnie zamknięcie", &card_decimal(e.close, false)),
            datum("Data ostatniej sesji", &e.last_session.map(|date| date.format("%d.%m.%Y").to_string()).unwrap_or_default()),
            datum("SMA200", &card_decimal(e.sma200, false)),
            datum("Odchylenie d", &card_decimal(e.d, true)),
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

fn datum(label: &str, value: &str) -> String {
    format!(
        "<div><dt>{}</dt><dd>{}</dd></div>",
        escape(label),
        escape(value)
    )
}

fn decimal(value: Option<Decimal>, percent: bool) -> String {
    format_decimal(value, percent, 4)
}

fn card_decimal(value: Option<Decimal>, percent: bool) -> String {
    format_decimal(value, percent, 2).replace('.', ",")
}

fn format_decimal(value: Option<Decimal>, percent: bool, places: u32) -> String {
    value
        .and_then(|value| {
            if percent {
                value.checked_mul(Decimal::from(100))
            } else {
                Some(value)
            }
        })
        .map(|value| {
            format!(
                "{}{}",
                value.round_dp(places).normalize(),
                if percent { "%" } else { "" }
            )
        })
        .unwrap_or_default()
}

fn score(value: Option<i8>, with_arrow: bool) -> String {
    let Some(value) = value else {
        if with_arrow {
            return r#"<span class="score unavailable">Brak danych</span>"#.into();
        }
        return "<span class=\"score\" aria-label=\"brak danych\"></span>".into();
    };
    let (class, arrow) = match value.cmp(&0) {
        std::cmp::Ordering::Greater => ("positive", "↑"),
        std::cmp::Ordering::Less => ("negative", "↓"),
        std::cmp::Ordering::Equal => ("neutral", "—"),
    };
    let arrow = if with_arrow && value != 0 {
        format!("<span class=\"arrow\" aria-hidden=\"true\">{arrow}</span>")
    } else {
        String::new()
    };
    let number = if value < 0 {
        format!("−{}", -i16::from(value))
    } else {
        value.to_string()
    };
    format!("<span class=\"score {class}\">{arrow}<span>{number}</span></span>")
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
