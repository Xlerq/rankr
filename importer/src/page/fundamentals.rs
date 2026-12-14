use super::{
    card_decimal,
    company::{card_metric, datum},
    format_decimal, score,
};
use crate::{
    fundamental_points::{FundamentalPoints, ScoredReturn},
    gics_norms::{BANKS, Benchmark, Metric},
    model::Fundamentals,
    scorecard::CompanyCard,
};
use rust_decimal::Decimal;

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

pub(super) fn render_fundamental(card: &CompanyCard) -> String {
    if card.scores.is_bank {
        return card
            .scores
            .bank
            .as_ref()
            .map(render_bank_fundamental)
            .unwrap_or_default();
    }
    let Some((points, snapshot)) = &card.scores.fundamental else {
        return String::new();
    };
    let [_, _, equity_benchmark, debt_benchmark, cash_flow_benchmark] =
        points.benchmarks.unwrap_or([None; 5]);
    let report = &snapshot.fundamentals;
    let unit = format!("{} × {}", report.currency, report.unit_multiplier);
    let non_financial = card.scores.row.gics_sector != "Financials";
    let mut body = String::new();
    if let Some(returns) = &points.asset_returns {
        render_asset_returns(&mut body, returns, report, &unit);
    }
    if non_financial {
        render_margins(&mut body, card, points, report, &unit);
    }
    body.push_str(&ratio_metric(
        (
            "equity_ratio",
            "Kapitał",
            "Udział kapitału własnego w aktywach. Pokazuje, jaka część majątku spółki jest finansowana kapitałem własnym.",
        ),
        points.equity_ratio_points,
        points.ratios.equity_ratio,
        equity_benchmark,
        true,
        &unit,
        &[
            ("Kapitał własny", report.equity_parent),
            ("Aktywa", report.assets),
        ],
    ));
    if non_financial {
        body.push_str(&ratio_metric(
            (
                "debt_to_equity",
                "Dług",
                "Suma zobowiązań długo- i krótkoterminowych podzielona przez kapitał własny. Ujemny wynik daje −1 pkt.",
            ),
            points.debt_to_equity_points,
            points.ratios.debt_to_equity,
            debt_benchmark,
            false,
            &unit,
            &[
                ("Zobowiązania długoterminowe", report.long_term_liabilities),
                ("Zobowiązania krótkoterminowe", report.short_term_liabilities),
                ("Kapitał własny", report.equity_parent),
            ],
        ));
    }
    if non_financial || points.asset_returns.is_some() {
        body.push_str(&ratio_metric(
            (
                "ocf_to_net_income",
                "Gotówka",
                "Porównuje gotówkę wypracowaną w działalności operacyjnej z wykazanym zyskiem netto. Wynik 1 oznacza 1 zł gotówki na 1 zł zysku.",
            ),
            points.ocf_to_net_income_points,
            points.ratios.ocf_to_net_income,
            cash_flow_benchmark,
            false,
            &unit,
            &[
                ("Przepływy operacyjne", report.operating_cash_flow),
                ("Zysk netto", report.net_income_parent),
            ],
        ));
    }
    body
}

fn render_asset_returns(
    body: &mut String,
    [net, operating]: &[ScoredReturn; 2],
    report: &Fundamentals,
    unit: &str,
) {
    body.push_str(&ratio_metric(
        (
            "net_return_on_assets",
            "Zysk netto do aktywów",
            "Zysk netto przypisany jednostce dominującej w relacji do aktywów na koniec okresu. Wynik narastający przeliczono na skalę roczną.",
        ),
        net.points,
        net.value,
        net.benchmark,
        true,
        unit,
        &[("Zysk netto", report.net_income_parent), ("Aktywa", report.assets)],
    ));
    body.push_str(&ratio_metric(
        (
            "operating_return_on_assets",
            "Wynik operacyjny do aktywów",
            "Wynik operacyjny w relacji do aktywów na koniec okresu. Wynik narastający przeliczono na skalę roczną.",
        ),
        operating.points,
        operating.value,
        operating.benchmark,
        true,
        unit,
        &[("Wynik operacyjny", report.operating_profit), ("Aktywa", report.assets)],
    ));
}

fn render_margins(
    body: &mut String,
    card: &CompanyCard,
    points: &FundamentalPoints,
    report: &Fundamentals,
    unit: &str,
) {
    let [net_margin_benchmark, operating_margin_benchmark, ..] =
        points.benchmarks.unwrap_or([None; 5]);
    body.push_str(&ratio_metric(
        (
            "net_margin",
            "Marża netto",
            "Pokazuje, ile z każdych 100 zł przychodów zostaje spółce jako zysk po kosztach i podatkach.",
        ),
        points.net_margin_points,
        points.ratios.net_margin,
        net_margin_benchmark,
        true,
        unit,
        &[
            ("Zysk netto", report.net_income_parent),
            ("Przychody", report.revenue),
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
    body.push_str(&ratio_metric(
        (
            "operating_margin",
            "Marża operacyjna",
            "Pokazuje, ile z każdych 100 zł przychodów zostaje po kosztach działalności operacyjnej, przed odsetkami i podatkiem dochodowym.",
        ),
        points.operating_margin_points,
        points.ratios.operating_margin,
        operating_margin_benchmark,
        true,
        unit,
        &[
            ("Zysk operacyjny", report.operating_profit),
            ("Przychody", report.revenue),
        ],
    ));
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
    for ((kind, heading), metric) in BANKS.into_iter().zip(labels).zip(bank.metrics) {
        let value = |value| {
            if kind == Metric::Cet1Headroom {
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
        let amounts = match kind {
            Metric::Roe => [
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
            Metric::Cet1Headroom => [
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

fn ratio_metric(
    heading: (&str, &str, &str),
    points: Option<i8>,
    ratio: Option<Decimal>,
    benchmark: Option<Benchmark>,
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
