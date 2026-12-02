use std::str;

use anyhow::{Context, Result, ensure};
use reqwest::{Client, StatusCode, Url};
use scraper::{ElementRef, Html, Selector};

use super::{Bank, Quarter};

const ALIOR: &str =
    "https://www.aliorbank.pl/dodatkowe-informacje/relacje-inwestorskie/wyniki-finansowe.html";
const ERSTE: &str = "https://www.erste.pl/relacje-inwestorskie/sprawozdanie-finansowe";
const ERSTE_CAPITAL: &str = "https://www.erste.pl/relacje-inwestorskie/dokumenty-korporacyjne?sr=1";
const MBANK: &str = "https://www.mbank.pl/relacje-inwestorskie/wyniki/";
const PEKAO_FINANCIAL: &str =
    "https://www.pekao.com.pl/en/investors-relations/reports/financial-results.html";
const PEKAO_REPORTS: &str = "https://www.pekao.com.pl/en/investors-relations/reports/reports.html";
const PKO_REPORTS: &str = "https://www.pkobp.pl/en/investor-relations/financial-reports/";

pub(super) struct Sources {
    pub financial: Url,
    // ALIOR, MBANK and PKOBP use the investors' presentation for capital data.
    pub ratios: Option<Url>,
    pub capital: Option<Url>,
    pub prior_ratios: Option<Url>,
}

impl Sources {
    fn presentation(financial: Url, ratios: Url) -> Self {
        Self {
            financial,
            ratios: Some(ratios),
            capital: None,
            prior_ratios: None,
        }
    }
}

pub(super) async fn discover(client: &Client, bank: Bank, q: Quarter) -> Result<Option<Sources>> {
    match bank {
        Bank::Alior => alior(client, q).await,
        Bank::Erste => erste(client, q).await,
        Bank::MBank => mbank(client, q).await,
        Bank::Pekao => pekao(client, q).await,
        Bank::Pko => pko(client, q).await,
    }
}

async fn alior(client: &Client, q: Quarter) -> Result<Option<Sources>> {
    let url = Url::parse(ALIOR)?;
    let html = page(client, &url)
        .await?
        .context("missing Alior results page")?;
    let html = Html::parse_document(&html);
    let year = Selector::parse(&format!(r#"[id="{}"]"#, q.year)).expect("year selector");
    let Some(year) = html.select(&year).next() else {
        return Ok(None);
    };
    let year_short = format!("{}q{:02}", q.number, q.year % 100);
    let quarter = format!("{}q{}", q.number, q.year);
    let financial = link(year, &url, |href, _| {
        let path = compact_path(href);
        path.ends_with(".xlsx") && (path.contains(&year_short) || path.contains(&quarter))
    });
    let presentation = row_link(year, &url, "prezentacja", |href, _| {
        let path = compact_path(href);
        path.ends_with(".pdf")
            && (path.contains(&quarter)
                || (q.number == 4 && path.ends_with(&format!("aliorbank{}pl.pdf", q.year))))
    });
    Ok(financial
        .zip(presentation)
        .map(|(f, p)| Sources::presentation(f, p)))
}

async fn erste(client: &Client, q: Quarter) -> Result<Option<Sources>> {
    let url = Url::parse(ERSTE)?;
    let financials = page(client, &url)
        .await?
        .context("missing Erste results page")?;
    let pair = {
        let html = Html::parse_document(&financials);
        let financial = erste_link(&html, &url, "dane finansowe kwartalnie", q);
        let presentation = erste_link(&html, &url, "prezentacja", q);
        let prior = (q.number > 1)
            .then(|| {
                erste_link(
                    &html,
                    &url,
                    "prezentacja",
                    Quarter {
                        number: q.number - 1,
                        ..q
                    },
                )
            })
            .flatten();
        financial.zip(presentation).map(|(f, p)| (f, p, prior))
    };
    let Some((financial, presentation, prior_ratios)) = pair else {
        return Ok(None);
    };
    if q.number > 1 && prior_ratios.is_none() {
        return Ok(None);
    }
    let url = Url::parse(ERSTE_CAPITAL)?;
    let capital = page(client, &url)
        .await?
        .context("missing Erste capital disclosure page")?;
    let html = Html::parse_document(&capital);
    let date = q.end().format("%d.%m.%Y").to_string();
    let month = ["marca", "czerwca", "wrzesnia", "grudnia"][q.number as usize - 1];
    let long_date = format!(
        "{} {month} {}",
        if q.number == 1 || q.number == 4 {
            31
        } else {
            30
        },
        q.year
    );
    let capital = link(html.root_element(), &url, |_, text| {
        let text = fold_polish(text);
        text.contains("adekwatnosci kapitalowej")
            && text.contains(" pdf ")
            && (text.contains(&date) || text.contains(&long_date))
    });
    Ok(capital.map(|capital| Sources {
        financial,
        ratios: Some(presentation),
        capital: Some(capital),
        prior_ratios,
    }))
}

fn erste_link(html: &Html, url: &Url, row: &str, q: Quarter) -> Option<Url> {
    let tags: &[&str] = match q.number {
        1 => &["q1"],
        2 => &["h1", "q2"],
        3 => &["q3"],
        _ => &["q4", "fy"],
    };
    row_link(html.root_element(), url, row, |href, label| {
        let label = label.to_ascii_lowercase();
        href.contains("/regulation_file_server/")
            && tags
                .iter()
                .any(|tag| label.starts_with(&format!("{tag} {}", q.year)))
    })
}

async fn mbank(client: &Client, q: Quarter) -> Result<Option<Sources>> {
    let url = Url::parse(MBANK)?;
    let contents = page(client, &url)
        .await?
        .context("missing mBank results page")?;
    let html = Html::parse_document(&contents);
    let filename = format!("/{}/presentation-q{}-pol.pdf", q.year, q.number);
    let presentation = link(html.root_element(), &url, |href, text| {
        text == "Prezentacja" && href.ends_with(&filename)
    });
    let financial = link(html.root_element(), &url, |href, _| {
        href.contains("/spreadsheet/")
            && href.contains("financial-business-spreadsheet")
            && href.ends_with(".xlsx")
    });
    Ok(financial
        .zip(presentation)
        .map(|(f, p)| Sources::presentation(f, p)))
}

async fn pekao(client: &Client, q: Quarter) -> Result<Option<Sources>> {
    let mut reports = Url::parse(PEKAO_REPORTS)?;
    reports
        .query_pairs_mut()
        .append_pair(
            "category",
            if q.number == 4 {
                "annual-reports"
            } else {
                "financial-statements"
            },
        )
        .append_pair("year", &(q.year + i32::from(q.number == 4)).to_string());
    let financial = Url::parse(PEKAO_FINANCIAL)?;
    let (results, statements) = tokio::try_join!(page(client, &financial), page(client, &reports))?;
    let (Some(results), Some(statements)) = (results, statements) else {
        return Ok(None);
    };
    let results = Html::parse_document(&results);
    let statements = Html::parse_document(&statements);
    let financial = link(results.root_element(), &financial, |href, _| {
        href.to_ascii_lowercase().contains("excel_with_main_data") && href.ends_with(".xlsx")
    });
    let name = match q.number {
        1 => format!("group_for_the_first_quarter_of_{}", q.year),
        2 => format!("report_on_the_activities_bank_pekao_group_1h{}", q.year),
        3 => format!("group_for_the_third_quarter_of_{}", q.year),
        _ => format!("report_on_the_activities_bank_pekao_group_{}", q.year),
    };
    let capital = link(statements.root_element(), &reports, |href, _| {
        href.to_ascii_lowercase().contains(&name) && href.ends_with(".pdf")
    });
    Ok(financial.zip(capital).map(|(financial, capital)| Sources {
        financial,
        ratios: None,
        capital: Some(capital),
        prior_ratios: None,
    }))
}

async fn pko(client: &Client, q: Quarter) -> Result<Option<Sources>> {
    let suffix = match q.number {
        1 => format!("periodic-report-for-the-first-quarter-of-{}", q.year),
        2 => format!("periodic-report-for-the-first-half-of-{}", q.year),
        3 => format!("periodic-report-for-the-third-quarter-of-{}", q.year),
        _ => format!("{}-annual-report", q.year),
    };
    let url = Url::parse(PKO_REPORTS)?.join(&suffix)?;
    let Some(contents) = page(client, &url).await? else {
        return Ok(None);
    };
    let html = Html::parse_document(&contents);
    let financial = link(html.root_element(), &url, |href, label| {
        label.starts_with("XLSX Financial data")
            && href.split('?').next().is_some_and(|p| p.ends_with(".xlsx"))
    });
    let presentation = link(html.root_element(), &url, |href, label| {
        label.starts_with("PDF Presentation")
            && href.split('?').next().is_some_and(|p| p.ends_with(".pdf"))
    });
    Ok(financial
        .zip(presentation)
        .map(|(f, p)| Sources::presentation(f, p)))
}

fn row_link(
    root: ElementRef<'_>,
    base: &Url,
    heading: &str,
    matches: impl Fn(&str, &str) -> bool,
) -> Option<Url> {
    let rows = Selector::parse("tr").expect("row selector");
    let cell = Selector::parse("td, th").expect("cell selector");
    root.select(&rows)
        .filter(|row| {
            row.select(&cell)
                .next()
                .is_some_and(|c| fold_polish(&label(c)).starts_with(heading))
        })
        .find_map(|row| link(row, base, &matches))
}

fn link(root: ElementRef<'_>, base: &Url, matches: impl Fn(&str, &str) -> bool) -> Option<Url> {
    let links = Selector::parse("a[href]").expect("link selector");
    root.select(&links).find_map(|a| {
        let href = a.value().attr("href")?;
        if !matches(href, &label(a)) {
            return None;
        }
        let url = base.join(href).ok()?;
        (url.scheme() == "https" && url.host_str() == base.host_str()).then_some(url)
    })
}

fn label(element: ElementRef<'_>) -> String {
    element
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

fn compact_path(href: &str) -> String {
    href.to_ascii_lowercase()
        .replace("%20", "")
        .replace([' ', '-', '_'], "")
}

fn fold_polish(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter_map(|ch| {
            Some(match ch {
                'ą' => 'a',
                'ć' => 'c',
                'ę' => 'e',
                'ł' => 'l',
                'ń' => 'n',
                'ó' => 'o',
                'ś' => 's',
                'ź' | 'ż' => 'z',
                '\u{0300}'..='\u{036f}' => return None,
                ch => ch,
            })
        })
        .collect()
}

async fn page(client: &Client, url: &Url) -> Result<Option<String>> {
    let response = client
        .get(url.clone())
        .send()
        .await
        .with_context(|| format!("fetching {url}"))?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let bytes = read_body(response, 12 * 1024 * 1024).await?;
    Ok(Some(
        std::str::from_utf8(&bytes)
            .context("IR page is not UTF-8")?
            .to_owned(),
    ))
}

pub(super) async fn download(client: &Client, url: &Url) -> Result<Vec<u8>> {
    let response = client
        .get(url.clone())
        .send()
        .await
        .with_context(|| format!("fetching {url}"))?;
    read_body(response, 32 * 1024 * 1024).await
}

pub(super) async fn optional_download(
    client: &Client,
    url: Option<&Url>,
) -> Result<Option<Vec<u8>>> {
    match url {
        Some(url) => download(client, url).await.map(Some),
        None => Ok(None),
    }
}

async fn read_body(response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    let mut response = response.error_for_status()?;
    ensure!(
        response
            .content_length()
            .is_none_or(|length| length <= limit as u64),
        "document exceeds {limit} bytes"
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes.len() + chunk.len() <= limit,
            "document exceeds {limit} bytes"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
