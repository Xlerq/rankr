//! Local, server-rendered ranking and company scorecard.

mod company;
mod fundamentals;
mod weekly;

use company::render_company;
use weekly::render_shorts;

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

type PageError = (StatusCode, &'static str);
type PageResponse = Result<Html<String>, PageError>;
const UNKNOWN_COMPANY: PageError = (
    StatusCode::NOT_FOUND,
    "Nie znaleziono spółki o podanym kodzie.",
);

async fn index(State(state): State<PageState>) -> PageResponse {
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
) -> Result<(CompanyCard, NaiveDate), PageError> {
    let as_of = state.as_of();
    let card = tokio::task::spawn_blocking(move || scorecard::load(&state.archives, &code, as_of))
        .await
        .map_err(server_error)?
        .ok_or(UNKNOWN_COMPANY)?;
    Ok((card, as_of))
}

async fn company(State(state): State<PageState>, Path(code): Path<String>) -> PageResponse {
    let (card, _) = company_data(state, code).await?;
    Ok(Html(render_company(&card)))
}

#[derive(Deserialize)]
struct CompanyQuery {
    spolka: Option<String>,
}

fn selected_code(state: &PageState, company: Option<String>) -> Result<String, PageError> {
    if let Some(code) = company
        .as_deref()
        .map(str::trim)
        .filter(|code| !code.is_empty())
    {
        let code = code.to_ascii_uppercase();
        return state
            .archives
            .classifications
            .contains_key(&code)
            .then_some(code)
            .ok_or(UNKNOWN_COMPANY);
    }
    state
        .company_codes
        .iter()
        .find(|code| {
            state
                .archives
                .company(code)
                .is_some_and(|files| !files.histories.is_empty())
        })
        .or_else(|| state.company_codes.first())
        .cloned()
        .ok_or_else(|| server_error("Brak mapy spółek"))
}

async fn history(
    State(state): State<PageState>,
    Query(query): Query<CompanyQuery>,
) -> PageResponse {
    let code = selected_code(&state, query.spolka)?;
    let codes = state.company_codes.clone();
    let (card, _) = company_data(state, code).await?;
    Ok(Html(render_chart(&card, &codes)))
}

async fn seasonality(
    State(state): State<PageState>,
    Query(query): Query<CompanyQuery>,
) -> PageResponse {
    let code = selected_code(&state, query.spolka)?;
    let codes = state.company_codes.clone();
    let (card, as_of) = company_data(state, code).await?;
    Ok(Html(
        render_seasonality(&card, as_of, &codes).map_err(server_error)?,
    ))
}

async fn shorts(State(state): State<PageState>) -> PageResponse {
    let as_of = state.as_of();
    let board = tokio::task::spawn_blocking(move || {
        crate::weekly_shorts::board(&state.archives, &state.company_codes, as_of)
    })
    .await
    .map_err(server_error)?;
    Ok(Html(render_shorts(&board, as_of)))
}

fn server_error(error: impl Display) -> PageError {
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
        let code = escape(&row.code);
        body.push_str(&format!(
            r#"<tr><th scope="row"><a class="row-link company-name" href="/{code}">{code}</a></th>
<td class="sector">{}</td><td>{}</td><td>{}</td><td>{}</td><td class="final-score">{}</td></tr>"#,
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
        let code = escape(code);
        html.push_str(&format!(
            r#"<option value="{code}"{option}>{code}</option>"#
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
mod tests;
