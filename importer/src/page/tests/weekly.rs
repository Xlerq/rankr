use super::*;

#[test]
fn weekly_grouping_handles_iso_year_boundaries_and_missing_weeks() {
    use crate::weekly_shorts::ShortTotal;
    let observation = |at: &str, total| ShortTotal {
        fetched_at: at.parse().unwrap(),
        total: Decimal::from(total),
    };
    let readings = [
        observation("2021-01-18T10:00:00Z", 6),
        observation("2021-01-04T10:00:00Z", 4),
        observation("2020-12-31T10:00:00Z", 2),
        observation("2021-01-01T10:00:00Z", 3),
    ];
    let weeks = crate::weekly_shorts::group(readings);
    assert_eq!(
        weeks.keys().map(ToString::to_string).collect::<Vec<_>>(),
        ["2020-12-28", "2021-01-04", "2021-01-18"]
    );
    assert_eq!(
        weeks.values().map(|week| week.total).collect::<Vec<_>>(),
        [3, 4, 6].map(Decimal::from)
    );
}

#[test]
fn knf_board_has_multiple_companies_and_keeps_missing_observations_blank() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    for (code, name, at, value) in [
        ("KGHM", "old", "2026-09-08T12:00:00Z", Some("1.5")),
        ("KGHM", "new", "2026-09-18T12:00:00Z", None),
        ("PGE", "old", "2026-09-08T12:00:00Z", Some("0.7")),
    ] {
        let positions = value
            .map(|value| {
                json!([{"holder":"Holder", "net_short_position_percent":value,
            "position_date":"2026-09-07", "modify_date":"2026-09-07"}])
            })
            .unwrap_or(json!([]));
        write_json(
            root,
            &format!("{code}/{name}/shorts.json"),
            &json!({"code":code, "isin":format!("fixture-{code}"), "fetched_at":at, "positions":positions}),
        );
    }
    let index = ArchiveIndex::read(root).unwrap();
    let board = crate::weekly_shorts::board(
        &index,
        &["KGHM".into(), "PGE".into(), "PKOBP".into()],
        as_of(),
    );
    let html = ParsedHtml::parse_document(&render_shorts(&board, as_of()));
    assert_eq!(
        text(&html, ".knf-history tbody th"),
        ["KGHM", "PGE", "PKOBP"]
    );
    assert_eq!(
        text(&html, ".knf-board thead .weekly-heading"),
        ["2026-W37", "2026-W38"]
    );
    assert_eq!(
        text(&html, ".knf-board tbody .weekly-total"),
        ["1.5", "0", "0.7", "", "", ""]
    );
}

#[test]
fn knf_points_follow_weekly_changes_in_both_the_ranking_and_board() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    for (code, observations) in [
        ("KRUK", ["2.34", "2.30", "2.81", "2.75"]),
        ("ALLEGRO", ["0.76", "0.66", "0.66", "0.66"]),
        ("PGE", ["0", "0.6", "0.6", "0.6"]),
    ] {
        for (index, (at, total)) in [
            "2026-11-06T10:00:00Z",
            "2026-11-09T19:00:00Z",
            "2026-11-10T20:00:00Z",
            "2026-11-11T16:00:00Z",
        ]
        .into_iter()
        .zip(observations)
        .enumerate()
        {
            let positions = if total == "0" {
                json!([])
            } else {
                json!([{"holder":"Holder", "net_short_position_percent":total, "position_date":"2026-11-05", "modify_date":"2026-11-06"}])
            };
            write_json(
                root,
                &format!("{code}/{index}/shorts.json"),
                &json!({
                    "code":code, "isin":format!("fixture-{code}"), "fetched_at":at,
                    "positions":positions
                }),
            );
        }
    }
    write_json(
        root,
        "KRUK/future/shorts.json",
        &json!({
            "code":"KRUK", "isin":"fixture-KRUK", "fetched_at":"2026-11-16T10:00:00Z", "positions":[]
        }),
    );
    let index = ArchiveIndex::read(root).unwrap();
    let date = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
    let board = crate::weekly_shorts::board(
        &index,
        &["KRUK".into(), "ALLEGRO".into(), "PGE".into()],
        date,
    );
    let ranking = rank_directory(root, date).unwrap();
    for row in &board.rows {
        let company = scorecard::load(&index, &row.code, date).unwrap();
        assert_eq!(company.scores.row.sentiment_score, row.sentiment_score);
        assert_eq!(
            company.scores.newer_shorts.unwrap().fetched_at.date_naive(),
            date
        );
        assert_eq!(
            company.scores.older_shorts.unwrap().fetched_at.date_naive(),
            NaiveDate::from_ymd_opt(2026, 11, 6).unwrap()
        );
        assert_eq!(
            row.sentiment_score,
            ranking
                .rows
                .iter()
                .find(|ranked| ranked.code == row.code)
                .unwrap()
                .sentiment_score
        );
    }
    let html = ParsedHtml::parse_document(&render_shorts(&board, date));
    assert_eq!(text(&html, "tr[data-code=KRUK] .sentiment-point"), ["−1"]);
    assert_eq!(
        text(&html, "tr[data-code=KRUK] .weekly-total"),
        ["2.34", "2.75"]
    );
    assert_eq!(
        text(&html, "tr[data-code=ALLEGRO] .sentiment-point"),
        ["+1"]
    );
    assert_eq!(
        text(&html, "tr[data-code=ALLEGRO] .weekly-total"),
        ["0.76", "0.66"]
    );
    let weekly = html
        .select(&Selector::parse("tr[data-code=KRUK] .weekly-total").unwrap())
        .next_back()
        .unwrap();
    assert_eq!(
        weekly.value().attr("title"),
        Some("Ostatni odczyt: 2026-11-11 16:00 UTC")
    );
    assert_eq!(text(&html, "tr[data-code=KRUK] .knf-delta"), ["+0,41 p.p."]);
    assert_eq!(text(&html, "tr[data-code=KRUK] .knf-relative"), ["+17,52%"]);
    assert_eq!(
        text(&html, "tr[data-code=ALLEGRO] .knf-delta"),
        ["−0,10 p.p."]
    );
    assert_eq!(
        text(&html, "tr[data-code=ALLEGRO] .knf-relative"),
        ["−13,16%"]
    );
    assert_eq!(text(&html, "tr[data-code=PGE] .knf-delta"), ["+0,60 p.p."]);
    assert_eq!(text(&html, "tr[data-code=PGE] .knf-relative"), ["—"]);
    assert_eq!(text(&html, "tr[data-code=PGE] .sentiment-point"), ["−1"]);
}

#[test]
fn missing_comparison_does_not_become_a_zero_point_on_the_knf_board() {
    let directory = tempfile::tempdir().unwrap();
    write_json(
        directory.path(),
        "shorts.json",
        &json!({
            "code":"KGHM", "isin":"PLKGHM000017", "fetched_at":"2026-09-19T12:00:00Z", "positions":[]
        }),
    );
    let html = ParsedHtml::parse_document(&board_page(directory.path()));
    assert_eq!(text(&html, ".sentiment-point"), ["—"]);
    assert_eq!(text(&html, ".knf-delta, .knf-relative"), ["—", "—"]);
    assert_eq!(text(&html, ".weekly-total"), ["0"]);
}
