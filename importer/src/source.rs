//! HTTP access for the three data sources read by the ranking.

use chrono::{DateTime, Utc};
use reqwest::{Client, RequestBuilder};

use crate::{
    http,
    model::{Instrument, RawDocument, Source},
};

const FUNDAMENTALS_ENDPOINT: &str = "https://www.gpw.pl/ajaxindex.php";
const YAHOO_CHART_ENDPOINT: &str = "https://query1.finance.yahoo.com/v8/finance/chart/";
const KNF_ENDPOINT: &str = "https://rss.knf.gov.pl/rss_pub/JSON";

pub struct GpwClient {
    client: Client,
    endpoint: String,
}

impl GpwClient {
    pub fn new() -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: http::client()?,
            endpoint: FUNDAMENTALS_ENDPOINT.into(),
        })
    }

    pub async fn fetch_fundamentals(
        &self,
        instrument: &Instrument,
    ) -> Result<RawDocument, reqwest::Error> {
        self.fetch(Source::GpwNotoria, Some(instrument), || {
            self.client.get(&self.endpoint).query(&[
                ("action", "GPWListaSp"),
                ("code", instrument.code.as_str()),
                ("format", "html"),
                ("isin", instrument.isin.as_str()),
                ("lang", "PL"),
                ("start", "showNotoria"),
            ])
        })
        .await
    }

    async fn fetch(
        &self,
        source: Source,
        instrument: Option<&Instrument>,
        request: impl Fn() -> RequestBuilder,
    ) -> Result<RawDocument, reqwest::Error> {
        http::fetch(source, instrument, request).await
    }
}

/// Fetch the full series to include revisions of previously published candles.
pub struct YahooClient {
    client: Client,
    endpoint: String,
}

impl YahooClient {
    pub fn new() -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: http::client()?,
            endpoint: YAHOO_CHART_ENDPOINT.into(),
        })
    }

    pub async fn fetch_history(
        &self,
        instrument: &Instrument,
        symbol: &str,
        now: DateTime<Utc>,
    ) -> Result<RawDocument, reqwest::Error> {
        let url = format!("{}{symbol}", self.endpoint);
        // Explicit bounds request the full historical series at daily resolution.
        http::fetch(Source::YahooFinance, Some(instrument), || {
            self.client
                .get(&url)
                .query(&[("interval", "1d"), ("includeAdjustedClose", "true")])
                .query(&[("period1", 0), ("period2", now.timestamp())])
        })
        .await
    }
}

/// The current register uses an undocumented endpoint of the public KNF website.
pub struct KnfClient {
    client: Client,
    endpoint: String,
}

impl KnfClient {
    pub fn new() -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: http::client()?,
            endpoint: KNF_ENDPOINT.into(),
        })
    }

    pub async fn fetch_shorts(&self, offset: usize) -> Result<RawDocument, reqwest::Error> {
        http::fetch(Source::KnfShorts, None, || self.request_shorts(offset)).await
    }

    fn request_shorts(&self, offset: usize) -> RequestBuilder {
        let request = serde_json::json!({
            "cmd": "get",
            "method": "Default",
            "language": "pl",
            "limit": 100,
            "offset": offset,
            "search": [],
            "sort": [{"field": "HOLDER_FULL_NAME", "direction": "asc"}],
            "searchLogic": "AND",
            "searchValue": ""
        });
        self.client
            .post(&self.endpoint)
            .timeout(std::time::Duration::from_secs(10))
            .form(&[("request", request.to_string())])
    }
}

#[cfg(test)]
pub(crate) fn local_clients(base: &str) -> (GpwClient, YahooClient, KnfClient) {
    let client = Client::builder().no_proxy().build().unwrap();
    (
        GpwClient {
            client: client.clone(),
            endpoint: format!("{base}/reports"),
        },
        YahooClient {
            client: client.clone(),
            endpoint: format!("{base}/prices/"),
        },
        KnfClient {
            client,
            endpoint: format!("{base}/register"),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
        time::Duration,
    };

    #[test]
    fn knf_request_posts_a_form_for_the_complete_current_register() {
        let client = KnfClient::new().unwrap();
        let request = client.request_shorts(100).build().unwrap();
        assert_eq!(request.method(), reqwest::Method::POST);
        assert_eq!(
            request.url().as_str(),
            "https://rss.knf.gov.pl/rss_pub/JSON"
        );
        assert_eq!(
            request.headers()[header::CONTENT_TYPE],
            "application/x-www-form-urlencoded"
        );
        let body = std::str::from_utf8(request.body().unwrap().as_bytes().unwrap()).unwrap();
        let mut encoded_form = reqwest::Url::parse("https://example.invalid").unwrap();
        encoded_form.set_query(Some(body));
        let fields: Vec<_> = encoded_form.query_pairs().collect();
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].0, "request");
        let json: serde_json::Value = serde_json::from_str(&fields[0].1).unwrap();
        assert_eq!(json["cmd"], "get");
        assert_eq!(json["method"], "Default");
        assert_eq!(json["language"], "pl");
        assert_eq!(json["limit"], 100);
        assert_eq!(json["offset"], 100);
        assert_eq!(json["search"], serde_json::json!([]));
        assert_eq!(
            json["sort"],
            serde_json::json!([
                {"field": "HOLDER_FULL_NAME", "direction": "asc"}
            ])
        );
    }

    fn serve(responses: Vec<&'static str>) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = BufReader::new(&stream);
                loop {
                    let mut line = String::new();
                    assert!(request.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                }
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        (url, handle)
    }

    #[tokio::test]
    async fn preserves_http_error_responses_for_archiving() {
        let (url, server) = serve(vec![
            "HTTP/1.1 404 Not Found\r\nContent-Length: 7\r\nConnection: close\r\n\r\nmissing",
        ]);
        let source = GpwClient {
            client: Client::new(),
            endpoint: url.clone(),
        };
        let raw = source
            .fetch(Source::GpwNotoria, None, || source.client.get(&url))
            .await
            .unwrap();
        server.join().unwrap();
        assert_eq!(raw.http_status, 404);
        assert_eq!(raw.body, "missing");
        assert_eq!(raw.url, url);
    }

    #[tokio::test]
    async fn knf_retries_an_unavailable_register() {
        let (url, server) = serve(vec![
            "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy",
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nready",
        ]);
        let client = Client::builder().no_proxy().build().unwrap();
        let raw = http::fetch(Source::KnfShorts, None, || client.post(&url))
            .await
            .unwrap();
        server.join().unwrap();
        assert_eq!(raw.http_status, 200);
        assert_eq!(raw.body, "ready");
    }

    #[tokio::test]
    async fn retries_transient_server_errors() {
        let (url, server) = serve(vec![
            "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy",
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nready",
        ]);
        let source = GpwClient {
            client: Client::new(),
            endpoint: url.clone(),
        };
        let raw = source
            .fetch(Source::GpwNotoria, None, || source.client.get(&url))
            .await
            .unwrap();
        server.join().unwrap();
        assert_eq!(raw.http_status, 200);
        assert_eq!(raw.body, "ready");
    }

    fn serve_yahoo(status: u16, body: &str) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!(
            "http://{}/v8/finance/chart/",
            listener.local_addr().unwrap()
        );
        let response = format!(
            "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let handle = thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(std::time::Instant::now() < deadline, "request timed out");
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("local server failed: {error}"),
                }
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = BufReader::new(&stream);
            let mut first_line = String::new();
            request.read_line(&mut first_line).unwrap();
            loop {
                let mut line = String::new();
                assert!(request.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
            }
            stream.write_all(response.as_bytes()).unwrap();
            first_line
        });
        (url, handle)
    }

    #[tokio::test]
    async fn full_history_replaces_corrected_prices_and_rejects_truncated_responses() {
        use crate::{
            data_collect,
            history::{YahooSymbolMap, parse_history_document},
            model::DailyPriceHistory,
        };
        use chrono::TimeZone;
        use serde_json::{Value, json};

        let now = Utc.with_ymd_and_hms(2026, 10, 23, 12, 0, 0).unwrap();
        let symbols = YahooSymbolMap::bundled().unwrap();
        let instrument = symbols.instrument("KGHM").unwrap();
        let mut body: Value =
            serde_json::from_str(include_str!("../tests/fixtures/yahoo_daily.json")).unwrap();
        body["chart"]["result"][0]["timestamp"] = json!([20, 21, 22].map(|day| {
            Utc.with_ymd_and_hms(2026, 10, day, 8, 0, 0)
                .unwrap()
                .timestamp()
        }));
        let raw = RawDocument {
            instrument: Some(instrument.clone()),
            source: Source::YahooFinance,
            fetched_at: now,
            url: "https://query1.finance.yahoo.com/v8/finance/chart/KGH.WA?interval=1d".into(),
            http_status: 200,
            body: body.to_string(),
        };
        let mut initial = parse_history_document(&raw).unwrap();
        initial.candles.truncate(2);
        initial.source_url.push_str("&period1=123");
        initial.candles[0].adjusted_close = Some(initial.candles[0].close);
        let placeholder = &mut initial.candles[1];
        placeholder.open = placeholder.close;
        placeholder.high = placeholder.close;
        placeholder.low = placeholder.close;
        placeholder.volume = rust_decimal::Decimal::ZERO;
        initial.fetched_at = Utc.with_ymd_and_hms(2026, 10, 20, 19, 0, 0).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory
            .path()
            .join("2026-10-20_KGHM_history/history.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_vec(&initial).unwrap()).unwrap();

        let (endpoint, server) = serve_yahoo(200, &raw.body);
        let client = YahooClient {
            client: Client::builder().no_proxy().build().unwrap(),
            endpoint,
        };
        let saved = data_collect::latest_histories(std::slice::from_ref(&path)).remove("KGHM");
        assert_eq!(saved.as_ref().unwrap().full_fetch_day(), None);
        data_collect::collect_history(&client, &symbols, &instrument, directory.path(), saved, now)
            .await
            .unwrap();
        let request = server.join().unwrap();
        let requested = reqwest::Url::parse(&format!(
            "http://localhost{}",
            request.split_whitespace().nth(1).unwrap()
        ))
        .unwrap();
        let query: std::collections::HashMap<_, _> = requested.query_pairs().collect();
        assert_eq!(query["period1"], "0");
        assert_eq!(query["period2"], now.timestamp().to_string());
        assert_eq!(query["interval"], "1d");
        assert!(!query.contains_key("range"));
        let saved_bytes = std::fs::read(&path).unwrap();
        let saved: DailyPriceHistory = serde_json::from_slice(&saved_bytes).unwrap();
        assert_eq!(
            saved
                .candles
                .iter()
                .map(|candle| candle.date.to_string())
                .collect::<Vec<_>>(),
            ["2026-10-20", "2026-10-21", "2026-10-22"]
        );
        assert_eq!(saved.candles, parse_history_document(&raw).unwrap().candles);
        assert_ne!(
            saved.candles[0].adjusted_close,
            initial.candles[0].adjusted_close
        );
        let history = data_collect::latest_histories(std::slice::from_ref(&path))
            .remove("KGHM")
            .unwrap();
        assert_eq!(
            history.full_fetch_day(),
            Some(saved.fetched_at.date_naive())
        );

        let mut truncated = body.clone();
        truncated["chart"]["result"][0]["indicators"]["quote"][0]["close"][1] = Value::Null;
        body["chart"]["result"][0]["timestamp"] = Value::Null;
        for (invalid, reason) in [
            (truncated, "missing previously saved sessions"),
            (body, "missing daily timestamps"),
        ] {
            let (endpoint, server) = serve_yahoo(200, &invalid.to_string());
            let client = YahooClient {
                client: Client::builder().no_proxy().build().unwrap(),
                endpoint,
            };
            let saved = data_collect::latest_histories(std::slice::from_ref(&path)).remove("KGHM");
            let error = data_collect::collect_history(
                &client,
                &symbols,
                &instrument,
                directory.path(),
                saved,
                now,
            )
            .await
            .unwrap_err();
            server.join().unwrap();
            assert!(format!("{error:#}").contains(reason));
            assert_eq!(std::fs::read(&path).unwrap(), saved_bytes);
        }
    }

    #[tokio::test]
    async fn pzu_refresh_keeps_a_saved_session_when_yahoo_returns_a_placeholder() {
        use crate::{
            data_collect,
            history::{YahooSymbolMap, parse_history_document},
        };
        use chrono::TimeZone;
        use serde_json::{Value, json};

        let symbols = YahooSymbolMap::bundled().unwrap();
        let instrument = symbols.instrument("PZU").unwrap();
        let now = Utc.with_ymd_and_hms(2026, 10, 8, 12, 0, 0).unwrap();
        let mut body: Value =
            serde_json::from_str(include_str!("../tests/fixtures/yahoo_daily.json")).unwrap();
        let series = &mut body["chart"]["result"][0];
        series["meta"]["symbol"] = json!("PZU.WA");
        series["timestamp"] = json!([5, 6, 7].map(|day| {
            Utc.with_ymd_and_hms(2026, 10, day, 8, 0, 0)
                .unwrap()
                .timestamp()
        }));
        let directory = tempfile::tempdir().unwrap();
        let raw = RawDocument {
            instrument: Some(instrument.clone()),
            source: Source::YahooFinance,
            fetched_at: now,
            url: "https://query1.finance.yahoo.com/v8/finance/chart/PZU.WA?interval=1d".into(),
            http_status: 200,
            body: body.to_string(),
        };
        let history = parse_history_document(&raw).unwrap();
        let path = crate::storage::archive_raw(directory.path(), &raw)
            .unwrap()
            .save_history(&history)
            .unwrap();
        let quote = &mut body["chart"]["result"][0]["indicators"]["quote"][0];
        for field in ["open", "high", "low", "close"] {
            quote[field][0] = json!(73.68);
        }
        quote["volume"][0] = json!(0);
        quote["close"][1] = json!(124);

        let (endpoint, server) = serve_yahoo(200, &body.to_string());
        let client = YahooClient {
            client: Client::builder().no_proxy().build().unwrap(),
            endpoint,
        };
        let saved = data_collect::latest_histories(std::slice::from_ref(&path)).remove("PZU");
        data_collect::collect_history(&client, symbols, &instrument, directory.path(), saved, now)
            .await
            .unwrap();
        server.join().unwrap();
        let saved = data_collect::latest_histories(&[path])
            .remove("PZU")
            .unwrap();
        assert_eq!(saved.history.candles[0], history.candles[0]);
        assert_eq!(saved.history.candles[1].close, 124.into());
        assert_eq!(saved.history.candles.len(), 3);
    }
}
