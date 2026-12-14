//! 五份 CSV 報表的安全編碼。

use std::io;

use csv::Writer;
use thiserror::Error;

use crate::report::{Metrics, Report};

/// 五份固定名稱的 CSV 內容。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CsvBundle {
    pub overview: Vec<u8>,
    pub virtual_keys: Vec<u8>,
    pub users: Vec<u8>,
    pub models: Vec<u8>,
    pub slow_requests: Vec<u8>,
}

impl CsvBundle {
    /// 固定的檔名與內容。
    #[must_use]
    pub fn files(&self) -> [(&str, &[u8]); 5] {
        [
            ("overview.csv", &self.overview),
            ("virtual_keys.csv", &self.virtual_keys),
            ("users.csv", &self.users),
            ("models.csv", &self.models),
            ("slow_requests.csv", &self.slow_requests),
        ]
    }
}

/// CSV 產生錯誤。
#[derive(Debug, Error)]
pub enum CsvReportError {
    #[error("CSV 編碼失敗")]
    Csv(#[from] csv::Error),
    #[error("CSV 緩衝區寫入失敗")]
    Io(#[from] io::Error),
}

/// 產生五份 CSV。
///
/// # Errors
///
/// 任一 CSV 欄位或緩衝區寫入失敗時回傳錯誤。
pub fn render_csv(report: &Report) -> Result<CsvBundle, CsvReportError> {
    Ok(CsvBundle {
        overview: overview_csv(report)?,
        virtual_keys: virtual_keys_csv(report)?,
        users: users_csv(report)?,
        models: models_csv(report)?,
        slow_requests: slow_requests_csv(report)?,
    })
}

fn overview_csv(report: &Report) -> Result<Vec<u8>, CsvReportError> {
    let mut writer = Writer::from_writer(Vec::new());
    let mut header = vec![
        "day",
        "start_day",
        "end_day",
        "timezone",
        "start_utc",
        "end_utc",
        "generated_at",
    ];
    header.extend(metrics_header());
    writer.write_record(header)?;
    let mut row = vec![
        report.info.day.to_string(),
        report.info.start_day.to_string(),
        report.info.end_day.to_string(),
        safe_text(&report.info.timezone),
        report.info.start_utc.to_rfc3339(),
        report.info.end_utc.to_rfc3339(),
        report.info.generated_at.to_rfc3339(),
    ];
    row.extend(metrics_values(&report.overview));
    writer.write_record(row)?;
    finish(writer)
}

fn virtual_keys_csv(report: &Report) -> Result<Vec<u8>, CsvReportError> {
    let mut writer = Writer::from_writer(Vec::new());
    let mut header = vec![
        "rank",
        "key_alias",
        "user_id",
        "user_email",
        "team_id",
        "team_alias",
        "organization_id",
        "organization_alias",
        "key_deleted",
    ];
    header.extend(metrics_header());
    writer.write_record(header)?;
    for item in &report.virtual_keys {
        let mut row = vec![
            item.rank.to_string(),
            safe_text(&item.key_alias),
            safe_optional(item.user_id.as_deref()),
            safe_optional(item.user_email.as_deref()),
            safe_optional(item.team_id.as_deref()),
            safe_optional(item.team_alias.as_deref()),
            safe_optional(item.organization_id.as_deref()),
            safe_optional(item.organization_alias.as_deref()),
            item.key_deleted
                .map(|value| value.to_string())
                .unwrap_or_default(),
        ];
        row.extend(metrics_values(&item.metrics));
        writer.write_record(row)?;
    }
    finish(writer)
}

fn users_csv(report: &Report) -> Result<Vec<u8>, CsvReportError> {
    let mut writer = Writer::from_writer(Vec::new());
    let mut header = vec!["rank", "user", "user_id", "user_email"];
    header.extend(metrics_header());
    writer.write_record(header)?;
    for item in &report.users {
        let mut row = vec![
            item.rank.to_string(),
            safe_text(&item.user),
            safe_optional(item.user_id.as_deref()),
            safe_optional(item.user_email.as_deref()),
        ];
        row.extend(metrics_values(&item.metrics));
        writer.write_record(row)?;
    }
    finish(writer)
}

fn models_csv(report: &Report) -> Result<Vec<u8>, CsvReportError> {
    let mut writer = Writer::from_writer(Vec::new());
    let mut header = vec!["rank", "model", "provider"];
    header.extend(metrics_header());
    writer.write_record(header)?;
    for item in &report.models {
        let mut row = vec![
            item.rank.to_string(),
            safe_text(&item.model),
            safe_optional(item.provider.as_deref()),
        ];
        row.extend(metrics_values(&item.metrics));
        writer.write_record(row)?;
    }
    finish(writer)
}

fn slow_requests_csv(report: &Report) -> Result<Vec<u8>, CsvReportError> {
    let mut writer = Writer::from_writer(Vec::new());
    writer.write_record([
        "rank",
        "request_id",
        "start_time",
        "key_alias",
        "user",
        "model",
        "status",
        "cost",
        "total_tokens",
        "latency_ms",
        "ttft_ms",
        "cache_hit",
        "retries",
        "litellm_overhead_ms",
    ])?;
    for item in &report.slow_requests {
        writer.write_record([
            item.rank.to_string(),
            safe_text(&item.request_id),
            item.start_time.to_rfc3339(),
            safe_text(&item.key_alias),
            safe_text(&item.user),
            safe_text(&item.model),
            safe_text(&item.status),
            item.cost.to_string(),
            item.total_tokens.to_string(),
            item.latency_ms.to_string(),
            optional_u64(item.ttft_ms),
            item.cache_hit.to_string(),
            item.retries.to_string(),
            optional_u64(item.litellm_overhead_ms),
        ])?;
    }
    finish(writer)
}

fn metrics_header() -> Vec<&'static str> {
    vec![
        "requests",
        "successful_requests",
        "failed_requests",
        "cost",
        "total_tokens",
        "prompt_tokens",
        "completion_tokens",
        "average_latency_ms",
        "p50_latency_ms",
        "p95_latency_ms",
        "p99_latency_ms",
        "max_latency_ms",
        "p50_ttft_ms",
        "p95_ttft_ms",
        "failure_rate_percent",
        "cache_hits",
        "cache_hit_rate_percent",
        "retries",
        "average_litellm_overhead_ms",
        "p95_litellm_overhead_ms",
        "peak_concurrency",
    ]
}

fn metrics_values(metrics: &Metrics) -> Vec<String> {
    vec![
        metrics.requests.to_string(),
        metrics.successful_requests.to_string(),
        metrics.failed_requests.to_string(),
        metrics.cost.to_string(),
        metrics.total_tokens.to_string(),
        metrics.prompt_tokens.to_string(),
        metrics.completion_tokens.to_string(),
        metrics.average_latency_ms.to_string(),
        metrics.p50_latency_ms.to_string(),
        metrics.p95_latency_ms.to_string(),
        metrics.p99_latency_ms.to_string(),
        metrics.max_latency_ms.to_string(),
        optional_u64(metrics.p50_ttft_ms),
        optional_u64(metrics.p95_ttft_ms),
        metrics.failure_rate_percent.to_string(),
        metrics.cache_hits.to_string(),
        metrics.cache_hit_rate_percent.to_string(),
        metrics.retries.to_string(),
        optional_u64(metrics.average_litellm_overhead_ms),
        optional_u64(metrics.p95_litellm_overhead_ms),
        metrics.peak_concurrency.to_string(),
    ]
}

fn optional_u64(value: Option<u64>) -> String {
    value.map(|value| value.to_string()).unwrap_or_default()
}

fn safe_optional(value: Option<&str>) -> String {
    value.map(safe_text).unwrap_or_default()
}

fn safe_text(value: &str) -> String {
    if value
        .chars()
        .next()
        .is_some_and(|first| matches!(first, '=' | '+' | '-' | '@' | '\t' | '\r'))
    {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

fn finish(mut writer: Writer<Vec<u8>>) -> Result<Vec<u8>, CsvReportError> {
    writer.flush()?;
    writer
        .into_inner()
        .map_err(|error| error.into_error().into())
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};
    use rust_decimal::Decimal;

    use super::*;
    use crate::report::{Metrics, Report, ReportInfo, SlowRequestRow, UserRow};

    fn report() -> Report {
        Report {
            info: ReportInfo {
                day: chrono::NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid day"),
                start_day: chrono::NaiveDate::from_ymd_opt(2026, 7, 1).expect("valid start day"),
                end_day: chrono::NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid end day"),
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
            },
            overview: Metrics::default(),
            virtual_keys: vec![],
            users: vec![UserRow {
                rank: 1,
                user: "=HYPERLINK(\"unsafe\")".into(),
                user_id: Some("+formula".into()),
                user_email: None,
                metrics: Metrics::default(),
            }],
            models: vec![],
            records: vec![],
            slow_requests: vec![SlowRequestRow {
                rank: 1,
                request_id: "req-1".into(),
                start_time: Utc
                    .with_ymd_and_hms(2026, 7, 23, 0, 0, 0)
                    .single()
                    .expect("valid start"),
                key_alias: "alias".into(),
                user: "user".into(),
                model: "model".into(),
                status: "success".into(),
                cost: Decimal::ZERO,
                total_tokens: 0,
                latency_ms: 1,
                ttft_ms: None,
                cache_hit: false,
                retries: 0,
                litellm_overhead_ms: None,
            }],
        }
    }

    #[test]
    fn emits_exactly_five_named_csv_files() {
        let bundle = render_csv(&report()).expect("CSV should render");
        let names: Vec<_> = bundle.files().map(|(name, _)| name).into_iter().collect();
        assert_eq!(
            names,
            [
                "overview.csv",
                "virtual_keys.csv",
                "users.csv",
                "models.csv",
                "slow_requests.csv"
            ]
        );
    }

    #[test]
    fn overview_csv_records_the_inclusive_range() {
        let bundle = render_csv(&report()).expect("CSV should render");
        let overview = String::from_utf8(bundle.overview).expect("UTF-8 CSV");
        assert!(overview.contains("day,start_day,end_day,timezone"));
        assert!(overview.contains("2026-07-23,2026-07-01,2026-07-23,Asia/Taipei"));
    }

    #[test]
    fn prefixes_formula_like_cells() {
        let bundle = render_csv(&report()).expect("CSV should render");
        let users = String::from_utf8(bundle.users).expect("UTF-8 CSV");
        assert!(users.contains("'=HYPERLINK"));
        assert!(users.contains("'+formula"));
    }
}
