//! Spend Log 的確定性彙總。

use std::cmp::Ordering;
use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Serialize;

use crate::api::SpendLog;

const SLOW_REQUEST_LIMIT: usize = 100;

/// 報表的時間與產生資訊。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ReportInfo {
    /// 區間最後一天；保留此欄位相容既有單日報表消費者。
    pub day: NaiveDate,
    /// 區間第一天（本地日期，含）。
    pub start_day: NaiveDate,
    /// 區間最後一天（本地日期，含）。
    pub end_day: NaiveDate,
    pub timezone: String,
    pub start_utc: DateTime<Utc>,
    pub end_utc: DateTime<Utc>,
    pub generated_at: DateTime<Utc>,
}

/// 一組用量指標。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Metrics {
    pub requests: u64,
    pub successful_requests: u64,
    pub failed_requests: u64,
    #[serde(with = "rust_decimal::serde::str")]
    pub cost: Decimal,
    pub total_tokens: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub average_latency_ms: u64,
    pub p50_latency_ms: u64,
    pub p95_latency_ms: u64,
    pub p99_latency_ms: u64,
    pub max_latency_ms: u64,
    pub p50_ttft_ms: Option<u64>,
    pub p95_ttft_ms: Option<u64>,
    #[serde(with = "rust_decimal::serde::str")]
    pub failure_rate_percent: Decimal,
    pub cache_hits: u64,
    #[serde(with = "rust_decimal::serde::str")]
    pub cache_hit_rate_percent: Decimal,
    pub retries: u64,
    pub average_litellm_overhead_ms: Option<u64>,
    pub p95_litellm_overhead_ms: Option<u64>,
    pub peak_concurrency: u64,
}

/// Virtual Key 排行列。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct VirtualKeyRow {
    pub rank: u64,
    pub key_alias: String,
    pub user_id: Option<String>,
    pub user_email: Option<String>,
    pub team_id: Option<String>,
    pub team_alias: Option<String>,
    pub organization_id: Option<String>,
    pub organization_alias: Option<String>,
    pub key_deleted: Option<bool>,
    pub metrics: Metrics,
}

/// 使用者排行列。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct UserRow {
    pub rank: u64,
    pub user: String,
    pub user_id: Option<String>,
    pub user_email: Option<String>,
    pub metrics: Metrics,
}

/// 模型排行列。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ModelRow {
    pub rank: u64,
    pub model: String,
    pub provider: Option<String>,
    pub metrics: Metrics,
}

/// 最慢請求列。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SlowRequestRow {
    pub rank: u64,
    pub request_id: String,
    pub start_time: DateTime<Utc>,
    pub key_alias: String,
    pub user: String,
    pub model: String,
    pub status: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub cost: Decimal,
    pub total_tokens: u64,
    pub latency_ms: u64,
    pub ttft_ms: Option<u64>,
    pub cache_hit: bool,
    pub retries: u32,
    pub litellm_overhead_ms: Option<u64>,
}

/// 供 HTML 在瀏覽器內依時間重算的單筆安全紀錄。
///
/// 只包含報表已使用的欄位；不包含 API Key Hash、Prompt、Response 或完整
/// Metadata。`key_group` 是不透明的序號，僅用來維持 Virtual Key 分組，
/// 無法反推出原始 Hash。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RecordRow {
    pub request_id: String,
    pub key_group: String,
    pub key_alias: String,
    pub user_id: Option<String>,
    pub user_email: Option<String>,
    pub team_id: Option<String>,
    pub team_alias: Option<String>,
    pub organization_id: Option<String>,
    pub organization_alias: Option<String>,
    pub key_deleted: Option<bool>,
    pub model: String,
    pub provider: Option<String>,
    pub status: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub cost: Decimal,
    pub total_tokens: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub start_time: DateTime<Utc>,
    pub end_time: DateTime<Utc>,
    pub latency_ms: u64,
    pub ttft_ms: Option<u64>,
    pub cache_hit: bool,
    pub retries: u32,
    pub litellm_overhead_ms: Option<u64>,
}

/// 完整報表資料。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Report {
    pub info: ReportInfo,
    pub overview: Metrics,
    pub virtual_keys: Vec<VirtualKeyRow>,
    pub users: Vec<UserRow>,
    pub models: Vec<ModelRow>,
    pub slow_requests: Vec<SlowRequestRow>,
    /// 區間內全部安全紀錄，供 HTML 切換時間後重算；CSV 不輸出此欄位。
    pub records: Vec<RecordRow>,
}

/// 排除規則；所有比對均為完整字串比對。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Exclusions {
    pub user_ids: Vec<String>,
    pub key_aliases: Vec<String>,
}

impl Exclusions {
    /// 套用排除規則。
    #[must_use]
    pub fn retain<'a>(&self, records: &'a [SpendLog]) -> Vec<&'a SpendLog> {
        records
            .iter()
            .filter(|record| {
                !record
                    .user_id
                    .as_ref()
                    .is_some_and(|user_id| self.user_ids.contains(user_id))
                    && !record
                        .metadata
                        .key_alias
                        .as_ref()
                        .is_some_and(|alias| self.key_aliases.contains(alias))
            })
            .collect()
    }
}

/// 產生所有彙總表。
#[must_use]
pub fn build_report(info: ReportInfo, records: &[&SpendLog]) -> Report {
    Report {
        info,
        overview: Metrics::from_records(records),
        virtual_keys: virtual_key_rows(records),
        users: user_rows(records),
        models: model_rows(records),
        slow_requests: slow_request_rows(records),
        records: record_rows(records),
    }
}

fn record_rows(records: &[&SpendLog]) -> Vec<RecordRow> {
    // 以內部 Hash 的排序指派不透明序號：分組穩定且與輸入順序無關，
    // 同時不把 Hash 本身寫入任何輸出。
    let internal_keys: std::collections::BTreeSet<String> = records
        .iter()
        .map(|record| {
            record
                .api_key_hash
                .clone()
                .unwrap_or_else(|| "unidentified".into())
        })
        .collect();
    let group_ids: BTreeMap<String, String> = internal_keys
        .into_iter()
        .enumerate()
        .map(|(index, internal_key)| (internal_key, format!("key-{}", index + 1)))
        .collect();

    let mut rows: Vec<RecordRow> = records
        .iter()
        .map(|record| {
            let internal_key = record
                .api_key_hash
                .clone()
                .unwrap_or_else(|| "unidentified".into());
            RecordRow {
                request_id: record.request_id.clone(),
                key_group: group_ids
                    .get(&internal_key)
                    .cloned()
                    .unwrap_or_else(|| "key-0".into()),
                key_alias: record
                    .metadata
                    .key_alias
                    .clone()
                    .unwrap_or_else(|| "未識別 Virtual Key".into()),
                user_id: record.user_id.clone(),
                user_email: record.metadata.user_email.clone(),
                team_id: record.team_id.clone(),
                team_alias: record.metadata.team_alias.clone(),
                organization_id: record.organization_id.clone(),
                organization_alias: record.metadata.organization_alias.clone(),
                key_deleted: record.metadata.key_deleted,
                model: record.model.clone(),
                provider: record.provider.clone(),
                status: record.status.clone(),
                cost: record.spend,
                total_tokens: record.total_tokens,
                prompt_tokens: record.prompt_tokens,
                completion_tokens: record.completion_tokens,
                start_time: record.start_time,
                end_time: record.end_time,
                latency_ms: record.request_duration_ms,
                ttft_ms: record.ttft_ms(),
                cache_hit: record.cache_hit,
                retries: record.metadata.retry_count,
                litellm_overhead_ms: record.metadata.litellm_overhead_ms,
            }
        })
        .collect();
    rows.sort_by(|left, right| {
        left.start_time
            .cmp(&right.start_time)
            .then_with(|| left.request_id.cmp(&right.request_id))
    });
    rows
}

impl Metrics {
    fn from_records(records: &[&SpendLog]) -> Self {
        if records.is_empty() {
            return Self::default();
        }

        let requests = len_u64(records);
        let successful_requests = records
            .iter()
            .filter(|record| is_success(&record.status))
            .count();
        let successful_requests = u64::try_from(successful_requests).unwrap_or(u64::MAX);
        let failed_requests = requests.saturating_sub(successful_requests);
        let cost = records
            .iter()
            .fold(Decimal::ZERO, |total, record| total + record.spend);
        let total_tokens = saturating_sum(records.iter().map(|record| record.total_tokens));
        let prompt_tokens = saturating_sum(records.iter().map(|record| record.prompt_tokens));
        let completion_tokens =
            saturating_sum(records.iter().map(|record| record.completion_tokens));
        let latencies: Vec<_> = records
            .iter()
            .map(|record| record.request_duration_ms)
            .collect();
        let ttfts: Vec<_> = records
            .iter()
            .filter_map(|record| record.ttft_ms())
            .collect();
        let overheads: Vec<_> = records
            .iter()
            .filter_map(|record| record.metadata.litellm_overhead_ms)
            .collect();
        let cache_hits = u64::try_from(records.iter().filter(|record| record.cache_hit).count())
            .unwrap_or(u64::MAX);
        let retries = saturating_sum(
            records
                .iter()
                .map(|record| u64::from(record.metadata.retry_count)),
        );

        Self {
            requests,
            successful_requests,
            failed_requests,
            cost,
            total_tokens,
            prompt_tokens,
            completion_tokens,
            average_latency_ms: average(&latencies).unwrap_or_default(),
            p50_latency_ms: percentile(&latencies, 50).unwrap_or_default(),
            p95_latency_ms: percentile(&latencies, 95).unwrap_or_default(),
            p99_latency_ms: percentile(&latencies, 99).unwrap_or_default(),
            max_latency_ms: latencies.iter().copied().max().unwrap_or_default(),
            p50_ttft_ms: percentile(&ttfts, 50),
            p95_ttft_ms: percentile(&ttfts, 95),
            failure_rate_percent: rate(failed_requests, requests),
            cache_hits,
            cache_hit_rate_percent: rate(cache_hits, requests),
            retries,
            average_litellm_overhead_ms: average(&overheads),
            p95_litellm_overhead_ms: percentile(&overheads, 95),
            peak_concurrency: peak_concurrency(records),
        }
    }
}

fn virtual_key_rows(records: &[&SpendLog]) -> Vec<VirtualKeyRow> {
    let groups = group_by(records, |record| {
        record
            .api_key_hash
            .clone()
            .unwrap_or_else(|| "unidentified".into())
    });
    let mut rows: Vec<_> = groups
        .into_iter()
        .map(|(internal_key, records)| {
            let first = records[0];
            (
                internal_key,
                VirtualKeyRow {
                    rank: 0,
                    key_alias: first
                        .metadata
                        .key_alias
                        .clone()
                        .unwrap_or_else(|| "未識別 Virtual Key".into()),
                    user_id: first.user_id.clone(),
                    user_email: first.metadata.user_email.clone(),
                    team_id: first.team_id.clone(),
                    team_alias: first.metadata.team_alias.clone(),
                    organization_id: first.organization_id.clone(),
                    organization_alias: first.metadata.organization_alias.clone(),
                    key_deleted: first.metadata.key_deleted,
                    metrics: Metrics::from_records(&records),
                },
            )
        })
        .collect();
    rows.sort_by(|left, right| {
        compare_metrics(&left.1.metrics, &right.1.metrics)
            .then_with(|| left.1.key_alias.cmp(&right.1.key_alias))
            .then_with(|| left.0.cmp(&right.0))
    });
    rows.into_iter()
        .enumerate()
        .map(|(index, (_, mut row))| {
            row.rank = rank(index);
            row
        })
        .collect()
}

fn user_rows(records: &[&SpendLog]) -> Vec<UserRow> {
    let groups = group_by(records, |record| {
        record
            .user_id
            .clone()
            .or_else(|| record.metadata.user_email.clone())
            .unwrap_or_else(|| "unidentified".into())
    });
    let mut rows: Vec<_> = groups
        .into_iter()
        .map(|(internal_key, records)| {
            let first = records[0];
            (
                internal_key,
                UserRow {
                    rank: 0,
                    user: first
                        .metadata
                        .user_email
                        .clone()
                        .or_else(|| first.user_id.clone())
                        .unwrap_or_else(|| "未識別使用者".into()),
                    user_id: first.user_id.clone(),
                    user_email: first.metadata.user_email.clone(),
                    metrics: Metrics::from_records(&records),
                },
            )
        })
        .collect();
    rows.sort_by(|left, right| {
        compare_metrics(&left.1.metrics, &right.1.metrics)
            .then_with(|| left.1.user.cmp(&right.1.user))
            .then_with(|| left.0.cmp(&right.0))
    });
    rows.into_iter()
        .enumerate()
        .map(|(index, (_, mut row))| {
            row.rank = rank(index);
            row
        })
        .collect()
}

fn model_rows(records: &[&SpendLog]) -> Vec<ModelRow> {
    let groups = group_by(records, |record| record.model.clone());
    let mut rows: Vec<_> = groups
        .into_iter()
        .map(|(model, records)| ModelRow {
            rank: 0,
            model,
            provider: records[0].provider.clone(),
            metrics: Metrics::from_records(&records),
        })
        .collect();
    rows.sort_by(|left, right| {
        compare_metrics(&left.metrics, &right.metrics).then_with(|| left.model.cmp(&right.model))
    });
    for (index, row) in rows.iter_mut().enumerate() {
        row.rank = rank(index);
    }
    rows
}

fn slow_request_rows(records: &[&SpendLog]) -> Vec<SlowRequestRow> {
    let mut records = records.to_vec();
    records.sort_by(|left, right| {
        right
            .request_duration_ms
            .cmp(&left.request_duration_ms)
            .then_with(|| left.request_id.cmp(&right.request_id))
    });
    records
        .into_iter()
        .take(SLOW_REQUEST_LIMIT)
        .enumerate()
        .map(|(index, record)| SlowRequestRow {
            rank: rank(index),
            request_id: record.request_id.clone(),
            start_time: record.start_time,
            key_alias: record
                .metadata
                .key_alias
                .clone()
                .unwrap_or_else(|| "未識別 Virtual Key".into()),
            user: record
                .metadata
                .user_email
                .clone()
                .or_else(|| record.user_id.clone())
                .unwrap_or_else(|| "未識別使用者".into()),
            model: record.model.clone(),
            status: record.status.clone(),
            cost: record.spend,
            total_tokens: record.total_tokens,
            latency_ms: record.request_duration_ms,
            ttft_ms: record.ttft_ms(),
            cache_hit: record.cache_hit,
            retries: record.metadata.retry_count,
            litellm_overhead_ms: record.metadata.litellm_overhead_ms,
        })
        .collect()
}

fn group_by<'a>(
    records: &[&'a SpendLog],
    key: impl Fn(&SpendLog) -> String,
) -> BTreeMap<String, Vec<&'a SpendLog>> {
    let mut groups: BTreeMap<String, Vec<&SpendLog>> = BTreeMap::new();
    for record in records {
        groups.entry(key(record)).or_default().push(record);
    }
    for records in groups.values_mut() {
        records.sort_unstable_by(|left, right| left.request_id.cmp(&right.request_id));
    }
    groups
}

fn compare_metrics(left: &Metrics, right: &Metrics) -> Ordering {
    right
        .cost
        .cmp(&left.cost)
        .then_with(|| right.requests.cmp(&left.requests))
}

fn rank(index: usize) -> u64 {
    u64::try_from(index.saturating_add(1)).unwrap_or(u64::MAX)
}

fn len_u64<T>(values: &[T]) -> u64 {
    u64::try_from(values.len()).unwrap_or(u64::MAX)
}

fn is_success(status: &str) -> bool {
    status.eq_ignore_ascii_case("success")
}

fn rate(numerator: u64, denominator: u64) -> Decimal {
    if denominator == 0 {
        return Decimal::ZERO;
    }
    (Decimal::from(numerator) * Decimal::ONE_HUNDRED / Decimal::from(denominator)).round_dp(4)
}

fn saturating_sum(values: impl Iterator<Item = u64>) -> u64 {
    values.fold(0_u64, u64::saturating_add)
}

fn average(values: &[u64]) -> Option<u64> {
    let count = u128::try_from(values.len()).ok()?;
    if count == 0 {
        return None;
    }
    let total = values.iter().map(|value| u128::from(*value)).sum::<u128>();
    u64::try_from((total + count / 2) / count).ok()
}

/// 最近順位百分位數。
fn percentile(values: &[u64], percentile: usize) -> Option<u64> {
    if values.is_empty() || percentile == 0 || percentile > 100 {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let position = sorted.len().saturating_mul(percentile).div_ceil(100);
    sorted.get(position.saturating_sub(1)).copied()
}

fn peak_concurrency(records: &[&SpendLog]) -> u64 {
    let mut events = Vec::with_capacity(records.len().saturating_mul(2));
    for record in records {
        if record.end_time > record.start_time {
            events.push((record.start_time, 1_i8));
            events.push((record.end_time, -1_i8));
        }
    }
    events.sort_unstable();

    let mut current = 0_i64;
    let mut peak = 0_i64;
    for (_, delta) in events {
        current = (current + i64::from(delta)).max(0);
        peak = peak.max(current);
    }
    u64::try_from(peak).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use serde_json::json;

    use super::*;

    fn log(
        request_id: &str,
        key_hash: &str,
        model: &str,
        spend: &str,
        start_second: u32,
        duration_ms: u64,
    ) -> SpendLog {
        let start = Utc
            .with_ymd_and_hms(2026, 7, 23, 0, 0, start_second)
            .single()
            .expect("valid start");
        let end = start + chrono::Duration::milliseconds(i64::try_from(duration_ms).unwrap());
        SpendLog::try_from(json!({
            "request_id": request_id,
            "api_key": key_hash,
            "spend": spend,
            "total_tokens": 100,
            "prompt_tokens": 60,
            "completion_tokens": 40,
            "startTime": start.to_rfc3339(),
            "endTime": end.to_rfc3339(),
            "completionStartTime": (start + chrono::Duration::milliseconds(100)).to_rfc3339(),
            "request_duration_ms": duration_ms,
            "model": model,
            "user": "user-1",
            "status": "success",
            "metadata": {
                "user_api_key_alias": format!("alias-{key_hash}"),
                "user_api_key_user_email": "student@example.com",
                "retry_count": 1,
                "litellm_overhead_time_ms": 10
            }
        }))
        .expect("valid log")
    }

    fn info() -> ReportInfo {
        ReportInfo {
            day: NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid day"),
            start_day: NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid day"),
            end_day: NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid day"),
            timezone: "Asia/Taipei".into(),
            start_utc: Utc
                .with_ymd_and_hms(2026, 7, 22, 16, 0, 0)
                .single()
                .expect("valid start"),
            end_utc: Utc
                .with_ymd_and_hms(2026, 7, 23, 16, 0, 0)
                .single()
                .expect("valid end"),
            generated_at: Utc
                .with_ymd_and_hms(2026, 7, 23, 17, 0, 0)
                .single()
                .expect("valid generated time"),
        }
    }

    #[test]
    fn aggregates_decimal_cost_tokens_percentiles_and_concurrency() {
        let records = [
            log("req-1", "hash-a", "model-a", "0.1", 0, 2_000),
            log("req-2", "hash-a", "model-a", "0.2", 1, 4_000),
            log("req-3", "hash-b", "model-b", "0.3", 3, 1_000),
        ];
        let refs: Vec<_> = records.iter().collect();
        let report = build_report(info(), &refs);

        assert_eq!(report.overview.cost, Decimal::new(6, 1));
        assert_eq!(report.overview.total_tokens, 300);
        assert_eq!(report.overview.average_latency_ms, 2_333);
        assert_eq!(report.overview.p50_latency_ms, 2_000);
        assert_eq!(report.overview.p95_latency_ms, 4_000);
        assert_eq!(report.overview.peak_concurrency, 2);
        assert_eq!(report.overview.retries, 3);
        assert_eq!(report.virtual_keys[0].key_alias, "alias-hash-a");
        assert_eq!(report.models[0].model, "model-a");
        assert_eq!(report.slow_requests[0].request_id, "req-2");
    }

    #[test]
    fn failed_and_cache_rates_use_all_requests() {
        let mut records = [
            log("req-1", "hash-a", "model-a", "0", 0, 10),
            log("req-2", "hash-a", "model-a", "0", 1, 10),
        ];
        records[0].status = "failure".into();
        records[1].cache_hit = true;
        let refs: Vec<_> = records.iter().collect();
        let metrics = Metrics::from_records(&refs);
        assert_eq!(metrics.failure_rate_percent, Decimal::from(50));
        assert_eq!(metrics.cache_hit_rate_percent, Decimal::from(50));
    }

    #[test]
    fn stable_ranking_uses_name_after_equal_metrics() {
        let records = [
            log("req-b", "hash-b", "model-b", "0.1", 0, 10),
            log("req-a", "hash-a", "model-a", "0.1", 1, 10),
        ];
        let refs: Vec<_> = records.iter().collect();
        let report = build_report(info(), &refs);
        assert_eq!(report.models[0].model, "model-a");
        assert_eq!(report.models[1].model, "model-b");
    }

    #[test]
    fn records_are_time_sorted_with_opaque_key_groups() {
        let records = [
            log("req-b", "hash-b", "model-b", "0.1", 5, 10),
            log("req-a", "hash-a", "model-a", "0.1", 1, 10),
            log("req-c", "hash-a", "model-a", "0.1", 9, 10),
        ];
        let refs: Vec<_> = records.iter().collect();
        let report = build_report(info(), &refs);
        let ids: Vec<_> = report
            .records
            .iter()
            .map(|row| row.request_id.as_str())
            .collect();
        assert_eq!(ids, ["req-a", "req-b", "req-c"]);
        assert_eq!(report.records[0].key_group, report.records[2].key_group);
        assert_ne!(report.records[0].key_group, report.records[1].key_group);
        let serialized = serde_json::to_string(&report.records).expect("serializable records");
        // Alias 本身含 hash 字樣（測試資料），改查完整 JSON 字串值。
        assert!(!serialized.contains(r#""hash-a""#));
        assert!(!serialized.contains(r#""hash-b""#));
        assert!(serialized.contains(r#""key_group":"key-"#));
    }

    #[test]
    fn exclusions_match_exact_user_id_and_alias() {
        let records = vec![
            log("req-a", "hash-a", "model-a", "0.1", 0, 10),
            log("req-b", "hash-b", "model-b", "0.1", 1, 10),
        ];
        let exclusions = Exclusions {
            user_ids: vec![],
            key_aliases: vec!["alias-hash-a".into()],
        };
        let retained = exclusions.retain(&records);
        assert_eq!(retained.len(), 1);
        assert_eq!(retained[0].request_id, "req-b");
    }
}
