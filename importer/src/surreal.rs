//! Persist and query historical rankings through SurrealDB's HTTP RPC API.

use std::{env, path::PathBuf, time::Duration};

use anyhow::{Context, Result, ensure};
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::company_archive::{RankingSnapshot, read_json};

pub(crate) struct RankingDatabase {
    client: Client,
    endpoint: Url,
    user: String,
    password: String,
}

#[derive(Deserialize)]
struct RpcResponse {
    result: Option<Vec<Statement>>,
    error: Option<Value>,
}

#[derive(Deserialize)]
struct Statement {
    status: String,
    result: Value,
}

#[derive(Deserialize)]
struct SnapshotRecord {
    snapshot: RankingSnapshot,
}

impl RankingDatabase {
    pub fn from_env() -> Result<Option<Self>> {
        let Some(endpoint) = env::var_os("RANKR_SURREAL_URL") else {
            return Ok(None);
        };
        let mut endpoint = Url::parse(endpoint.to_str().context("invalid RANKR_SURREAL_URL")?)
            .context("invalid RANKR_SURREAL_URL")?;
        ensure!(
            matches!(endpoint.scheme(), "http" | "https")
                && endpoint.has_host()
                && endpoint.username().is_empty()
                && endpoint.password().is_none()
                && endpoint.path() == "/"
                && endpoint.query().is_none()
                && endpoint.fragment().is_none(),
            "RANKR_SURREAL_URL must be an HTTP(S) origin without credentials"
        );
        ensure!(
            endpoint.scheme() == "https"
                || matches!(
                    endpoint.host_str(),
                    Some("localhost" | "127.0.0.1" | "[::1]")
                ),
            "SurrealDB requires HTTPS outside localhost"
        );
        endpoint.set_path("/rpc");
        let user = env::var("RANKR_SURREAL_USER").context("missing RANKR_SURREAL_USER")?;
        let password =
            env::var("RANKR_SURREAL_PASSWORD").context("missing RANKR_SURREAL_PASSWORD")?;
        ensure!(
            !user.is_empty() && !password.is_empty(),
            "empty SurrealDB credentials"
        );
        Ok(Some(Self {
            client: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(10))
                .build()?,
            endpoint,
            user,
            password,
        }))
    }

    pub async fn sync(&self, mut paths: Vec<PathBuf>) -> Result<Vec<RankingSnapshot>> {
        paths.sort();
        self.query(
            "DEFINE NAMESPACE IF NOT EXISTS rankr; DEFINE DATABASE IF NOT EXISTS rankr;\
             DEFINE TABLE IF NOT EXISTS ranking_snapshot SCHEMALESS;",
            json!({}),
        )
        .await?;
        for batch in paths.chunks(32) {
            let mut rows = Vec::new();
            for path in batch {
                let data: Value = match read_json(path) {
                    Ok(data) => data,
                    Err(error) => {
                        eprintln!("Skipping ranking {}: {error:#}", path.display());
                        continue;
                    }
                };
                if let Err(error) = serde_json::from_value::<RankingSnapshot>(data.clone()) {
                    eprintln!("Skipping ranking {}: {error}", path.display());
                    continue;
                }
                let key = path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .context("invalid ranking archive directory")?;
                rows.push(json!({ "key": key, "snapshot": data }));
            }
            if !rows.is_empty() {
                self.query(
                    "INSERT IGNORE INTO ranking_snapshot \
                     $rows.map(|$row| { id: type::record('ranking_snapshot', $row.key), \
                     computed_at: <datetime>$row.snapshot.computed_at, snapshot: $row.snapshot }) \
                     RETURN NONE;",
                    json!({ "rows": rows }),
                )
                .await?;
            }
        }
        let mut snapshots = Vec::new();
        loop {
            let mut results = self.query(
                "SELECT id, snapshot FROM ranking_snapshot ORDER BY id LIMIT 256 START $offset;",
                json!({ "offset": snapshots.len() }),
            ).await?;
            let batch: Vec<SnapshotRecord> = serde_json::from_value(
                results
                    .pop()
                    .context("missing ranking query result")?
                    .result,
            )
            .context("decoding rankings from SurrealDB")?;
            let done = batch.len() < 256;
            snapshots.extend(batch.into_iter().map(|record| record.snapshot));
            if done {
                return Ok(snapshots);
            }
        }
    }

    async fn query(&self, sql: &str, variables: Value) -> Result<Vec<Statement>> {
        let response = self
            .client
            .post(self.endpoint.clone())
            .header("Surreal-NS", "rankr")
            .header("Surreal-DB", "rankr")
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .basic_auth(&self.user, Some(&self.password))
            .body(json!({ "id": 1, "method": "query", "params": [sql, variables] }).to_string())
            .send()
            .await
            .context("connecting to SurrealDB")?
            .error_for_status()
            .context("SurrealDB rejected the request")?;
        let response: RpcResponse = serde_json::from_slice(&response.bytes().await?)
            .context("decoding SurrealDB RPC response")?;
        ensure!(
            response.error.is_none(),
            "SurrealDB RPC error: {:?}",
            response.error
        );
        let result = response.result.context("missing SurrealDB RPC result")?;
        for statement in &result {
            ensure!(
                statement.status == "OK",
                "SurrealDB query failed: {}",
                statement.result
            );
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::company_archive::ArchiveIndex;

    #[tokio::test]
    #[ignore = "requires a dedicated, empty SurrealDB instance configured via RANKR_SURREAL_* variables"]
    async fn surreal_preserves_ranking_history() -> Result<()> {
        let database =
            RankingDatabase::from_env()?.context("missing test database configuration")?;
        ensure!(
            database.sync(Vec::new()).await?.is_empty(),
            "test database must be empty"
        );
        let archive = tempfile::tempdir()?;
        let snapshot = archive.path().join("2026-12-09_11-23-00.123456789Z");
        std::fs::create_dir(&snapshot)?;
        let path = snapshot.join("ranking.json");
        std::fs::write(
            &path,
            json!({
                "as_of": "2026-12-09",
                "computed_at": "2026-12-09T11:23:00.123456789Z",
                "scoring_version": "test",
                "rows": [
                    { "code": "ALLEGRO", "fundamental_score": 4, "technical_score": 2,
                      "sentiment_score": 1, "final_score": 7 },
                    { "code": "DINOPL", "final_score": null },
                    { "code": "KGHM", "final_score": 0 },
                ],
            })
            .to_string(),
        )?;

        assert_eq!(database.sync(vec![path.clone()]).await?.len(), 1);
        assert_eq!(database.sync(vec![path]).await?.len(), 1);
        let snapshots = database.sync(Vec::new()).await?;
        assert_eq!(snapshots.len(), 1);
        let (mut index, _) = ArchiveIndex::scan(archive.path())?;
        let date = index
            .load_snapshots(snapshots)
            .context("missing ranking date")?;
        assert_eq!(date.to_string(), "2026-12-09");
        for (code, score) in [("ALLEGRO", Some(7)), ("DINOPL", None), ("KGHM", Some(0))] {
            let scores = &index.company(code).context("missing company")?.scores;
            assert_eq!(scores.len(), 1);
            assert_eq!(scores[0].score, score);
        }
        Ok(())
    }
}
