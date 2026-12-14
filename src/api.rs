//! `LiteLLM` 管理 API 的安全讀取邊界。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, Utc};
use reqwest::header::{AUTHORIZATION, HeaderValue};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;
use url::Url;

const SPEND_LOGS_PATH: &str = "spend/logs/v2";
const DEFAULT_PAGE_SIZE: u32 = 100;
const DEFAULT_REQUEST_ATTEMPTS: u8 = 3;
const DEFAULT_SNAPSHOT_ATTEMPTS: u8 = 3;

/// 一次報表查詢的 UTC 左閉右開區間。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UtcRange {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

impl UtcRange {
    /// 建立有效的查詢區間。
    ///
    /// # Errors
    ///
    /// `end` 不晚於 `start` 時回傳錯誤。
    pub fn new(start: DateTime<Utc>, end: DateTime<Utc>) -> Result<Self, ApiError> {
        if end <= start {
            return Err(ApiError::InvalidRange);
        }
        Ok(Self { start, end })
    }
}

/// 從 Metadata 明確挑選的非敏感報表欄位。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct SafeMetadata {
    pub key_alias: Option<String>,
    pub team_alias: Option<String>,
    pub user_email: Option<String>,
    pub organization_alias: Option<String>,
    pub key_deleted: Option<bool>,
    pub selected: BTreeMap<String, String>,
    pub error_code: Option<String>,
    pub retry_count: u32,
    pub litellm_overhead_ms: Option<u64>,
}

/// Spend Log 的安全正規化表示。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SpendLog {
    pub request_id: String,
    pub call_type: Option<String>,
    #[serde(skip_serializing)]
    pub(crate) api_key_hash: Option<String>,
    #[serde(with = "rust_decimal::serde::str")]
    pub spend: Decimal,
    pub total_tokens: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub start_time: DateTime<Utc>,
    pub end_time: DateTime<Utc>,
    pub completion_start_time: Option<DateTime<Utc>>,
    pub request_duration_ms: u64,
    pub model: String,
    pub model_id: Option<String>,
    pub model_group: Option<String>,
    pub provider: Option<String>,
    pub user_id: Option<String>,
    pub team_id: Option<String>,
    pub organization_id: Option<String>,
    pub status: String,
    pub cache_hit: bool,
    pub metadata: SafeMetadata,
}

impl SpendLog {
    /// 首個 Token 的延遲；非串流或資料不足時為 `None`。
    #[must_use]
    pub fn ttft_ms(&self) -> Option<u64> {
        self.completion_start_time.and_then(|completion_start| {
            let milliseconds = (completion_start - self.start_time).num_milliseconds();
            u64::try_from(milliseconds).ok()
        })
    }
}

#[derive(Debug, Deserialize)]
struct SpendLogsEnvelope {
    data: Vec<Value>,
    total: u64,
    page: u32,
    page_size: u32,
    total_pages: u32,
}

/// HTTP 與 `LiteLLM` 回應契約錯誤。
#[derive(Debug, Error)]
pub enum ApiError {
    #[error("LiteLLM Base URL 無效")]
    InvalidBaseUrl(#[source] url::ParseError),
    #[error("API Key 無法轉成安全的 HTTP Header")]
    InvalidApiKeyHeader,
    #[error("UTC 區間必須符合 start < end")]
    InvalidRange,
    #[error("LiteLLM 認證失敗")]
    Authentication,
    #[error("LiteLLM 權限不足")]
    PermissionDenied,
    #[error("LiteLLM API 受到限流")]
    RateLimited,
    #[error("LiteLLM 伺服器錯誤，HTTP {0}")]
    Server(u16),
    #[error("LiteLLM API 回傳未預期的 HTTP {0}")]
    HttpStatus(u16),
    #[error("LiteLLM API 請求失敗")]
    Transport(#[source] reqwest::Error),
    #[error("LiteLLM API 回傳畸形 JSON")]
    MalformedJson(#[source] serde_json::Error),
    #[error("LiteLLM Spend Log 契約不一致：{0}")]
    Contract(String),
    #[error("擷取期間 Spend Log 持續變動，無法建立一致快照")]
    SnapshotChanged,
}

impl ApiError {
    fn is_snapshot_instability(&self) -> bool {
        matches!(self, Self::Contract(message) if message.starts_with("快照："))
    }
}

/// 可調整的 HTTP 與一致性設定。
#[derive(Clone, Copy, Debug)]
pub struct ClientOptions {
    pub timeout: Duration,
    pub retry_delay: Duration,
    pub request_attempts: u8,
    pub snapshot_attempts: u8,
    pub page_size: u32,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            retry_delay: Duration::from_millis(200),
            request_attempts: DEFAULT_REQUEST_ATTEMPTS,
            snapshot_attempts: DEFAULT_SNAPSHOT_ATTEMPTS,
            page_size: DEFAULT_PAGE_SIZE,
        }
    }
}

/// 不在 `Debug` 中暴露憑證的 `LiteLLM` API Client。
pub struct LiteLlmClient {
    http: reqwest::Client,
    spend_logs_url: Url,
    key_list_url: Url,
    api_key: SecretString,
    options: ClientOptions,
}

impl fmt::Debug for LiteLlmClient {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LiteLlmClient")
            .field("spend_logs_url", &self.spend_logs_url)
            .field("key_list_url", &self.key_list_url)
            .field("api_key", &"[REDACTED]")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl LiteLlmClient {
    /// 建立 Client。
    ///
    /// # Errors
    ///
    /// Base URL、API Key Header 或 HTTP Client 設定無效時回傳錯誤。
    pub fn new(
        base_url: &str,
        api_key: impl Into<String>,
        options: ClientOptions,
    ) -> Result<Self, ApiError> {
        let normalized = format!("{}/", base_url.trim_end_matches('/'));
        let base = Url::parse(&normalized).map_err(ApiError::InvalidBaseUrl)?;
        let spend_logs_url = base
            .join(SPEND_LOGS_PATH)
            .map_err(ApiError::InvalidBaseUrl)?;
        let key_list_url = base.join("key/list").map_err(ApiError::InvalidBaseUrl)?;
        let http = reqwest::Client::builder()
            .timeout(options.timeout)
            .user_agent(concat!("litellm-reporter/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(ApiError::Transport)?;

        Ok(Self {
            http,
            spend_logs_url,
            key_list_url,
            api_key: SecretString::new(api_key.into()),
            options,
        })
    }

    /// 擷取經兩次讀取確認一致的 Spend Log 快照。
    ///
    /// `LiteLLM` 的 `end_date` 是包含式，本方法會查詢到 `range.end`，再於
    /// Client 端套用 `start <= startTime < end`，避免遺漏小數秒資料。
    ///
    /// # Errors
    ///
    /// HTTP、JSON、分頁或快照一致性驗證失敗時回傳錯誤。
    pub async fn fetch_spend_logs(&self, range: UtcRange) -> Result<Vec<SpendLog>, ApiError> {
        for attempt in 0..self.options.snapshot_attempts.max(1) {
            let first = match self.fetch_snapshot_once(range).await {
                Ok(records) => records,
                Err(error) if error.is_snapshot_instability() => {
                    self.pause_before_retry(attempt).await;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let second = match self.fetch_snapshot_once(range).await {
                Ok(records) => records,
                Err(error) if error.is_snapshot_instability() => {
                    self.pause_before_retry(attempt).await;
                    continue;
                }
                Err(error) => return Err(error),
            };

            if records_by_id(&first) == records_by_id(&second) {
                return Ok(first
                    .into_iter()
                    .filter(|record| {
                        record.start_time >= range.start && record.start_time < range.end
                    })
                    .collect());
            }
            self.pause_before_retry(attempt).await;
        }
        Err(ApiError::SnapshotChanged)
    }

    async fn fetch_snapshot_once(&self, range: UtcRange) -> Result<Vec<SpendLog>, ApiError> {
        let mut page = 1;
        let mut expected_total = None;
        let mut expected_pages = None;
        let mut records = Vec::new();
        let mut ids = BTreeSet::new();

        loop {
            let envelope = self.fetch_page(range, page).await?;
            validate_envelope(&envelope, page, self.options.page_size)?;

            if let Some(total) = expected_total {
                if total != envelope.total {
                    return Err(snapshot_error("分頁期間 total 改變"));
                }
            } else {
                expected_total = Some(envelope.total);
                expected_pages = Some(envelope.total_pages);
            }
            if expected_pages != Some(envelope.total_pages) {
                return Err(snapshot_error("分頁期間 total_pages 改變"));
            }

            for value in envelope.data {
                let record = SpendLog::try_from(value)?;
                if !ids.insert(record.request_id.clone()) {
                    return Err(snapshot_error("Request ID 重複"));
                }
                records.push(record);
            }

            if page >= envelope.total_pages {
                break;
            }
            page += 1;
        }

        let expected_total = expected_total.unwrap_or_default();
        if u64::try_from(records.len()).ok() != Some(expected_total) {
            return Err(snapshot_error("累計筆數與 total 不符"));
        }
        Ok(records)
    }

    async fn fetch_page(&self, range: UtcRange, page: u32) -> Result<SpendLogsEnvelope, ApiError> {
        let start_date = range.start.format("%Y-%m-%d %H:%M:%S").to_string();
        let end_date = range.end.format("%Y-%m-%d %H:%M:%S").to_string();

        let query = [
            ("start_date", start_date),
            ("end_date", end_date),
            ("page", page.to_string()),
            ("page_size", self.options.page_size.to_string()),
            ("sort_by", "startTime".into()),
            ("sort_order", "asc".into()),
        ];
        let value = self
            .authenticated_get_json(&self.spend_logs_url, &query)
            .await?;
        serde_json::from_value(value)
            .map_err(|error| ApiError::Contract(format!("無法解析 Spend Log 分頁回應：{error}")))
    }

    pub(crate) async fn authenticated_get_json(
        &self,
        url: &Url,
        query: &[(&str, String)],
    ) -> Result<Value, ApiError> {
        for attempt in 0..self.options.request_attempts.max(1) {
            let mut authorization =
                HeaderValue::from_str(&format!("Bearer {}", self.api_key.expose_secret()))
                    .map_err(|_| ApiError::InvalidApiKeyHeader)?;
            authorization.set_sensitive(true);

            let response = self
                .http
                .get(url.clone())
                .header(AUTHORIZATION, authorization)
                .query(query)
                .send()
                .await;

            match response {
                Ok(response) if response.status().is_success() => {
                    let bytes = response.bytes().await.map_err(ApiError::Transport)?;
                    return serde_json::from_slice(&bytes).map_err(ApiError::MalformedJson);
                }
                Ok(response) => {
                    let error = status_error(response.status().as_u16());
                    if should_retry_status(response.status().as_u16())
                        && attempt + 1 < self.options.request_attempts.max(1)
                    {
                        self.pause_before_retry(attempt).await;
                        continue;
                    }
                    return Err(error);
                }
                Err(error) => {
                    if attempt + 1 < self.options.request_attempts.max(1) {
                        self.pause_before_retry(attempt).await;
                        continue;
                    }
                    return Err(ApiError::Transport(error));
                }
            }
        }
        unreachable!("request_attempts.max(1) 至少執行一次")
    }

    pub(crate) fn key_list_url(&self) -> &Url {
        &self.key_list_url
    }

    pub(crate) fn page_size(&self) -> u32 {
        self.options.page_size
    }

    async fn pause_before_retry(&self, attempt: u8) {
        let factor = 1_u32 << u32::from(attempt.min(6));
        tokio::time::sleep(self.options.retry_delay.saturating_mul(factor)).await;
    }
}

fn records_by_id(records: &[SpendLog]) -> BTreeMap<&str, &SpendLog> {
    records
        .iter()
        .map(|record| (record.request_id.as_str(), record))
        .collect()
}

fn snapshot_error(message: &str) -> ApiError {
    ApiError::Contract(format!("快照：{message}"))
}

fn status_error(status: u16) -> ApiError {
    match status {
        401 => ApiError::Authentication,
        403 => ApiError::PermissionDenied,
        429 => ApiError::RateLimited,
        500..=599 => ApiError::Server(status),
        _ => ApiError::HttpStatus(status),
    }
}

fn should_retry_status(status: u16) -> bool {
    status == 429 || (500..=599).contains(&status)
}

fn validate_envelope(
    envelope: &SpendLogsEnvelope,
    requested_page: u32,
    requested_page_size: u32,
) -> Result<(), ApiError> {
    if envelope.page != requested_page {
        return Err(ApiError::Contract("回應頁次與請求頁次不同".into()));
    }
    if envelope.page_size != requested_page_size {
        return Err(ApiError::Contract("回應 page_size 與請求不同".into()));
    }
    if envelope.data.len() > requested_page_size as usize {
        return Err(ApiError::Contract("單頁資料超過 page_size".into()));
    }
    let expected_pages = if envelope.total == 0 {
        0
    } else {
        u32::try_from(envelope.total.div_ceil(u64::from(requested_page_size)))
            .map_err(|_| ApiError::Contract("total_pages 超出支援範圍".into()))?
    };
    if envelope.total_pages != expected_pages {
        return Err(snapshot_error("total_pages 與 total 不符"));
    }
    if envelope.total > 0 && envelope.data.is_empty() && requested_page <= envelope.total_pages {
        return Err(snapshot_error("有效頁次回傳空資料"));
    }
    Ok(())
}

impl TryFrom<Value> for SpendLog {
    type Error = ApiError;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        let object = value
            .as_object()
            .ok_or_else(|| ApiError::Contract("Spend Log 必須是 JSON Object".into()))?;
        let request_id = required_string(object, "request_id")?;
        let start_time = required_datetime(object, "startTime")?;
        let end_time = required_datetime(object, "endTime")?;
        let spend = required_decimal(object, "spend")?;
        let total_tokens = required_u64(object, "total_tokens")?;
        let duration_from_time =
            u64::try_from((end_time - start_time).num_milliseconds()).unwrap_or_default();
        let metadata = safe_metadata(object.get("metadata"));

        Ok(Self {
            request_id,
            call_type: optional_string(object, "call_type"),
            api_key_hash: optional_string(object, "api_key"),
            spend,
            total_tokens,
            prompt_tokens: optional_u64(object, "prompt_tokens").unwrap_or_default(),
            completion_tokens: optional_u64(object, "completion_tokens").unwrap_or_default(),
            start_time,
            end_time,
            completion_start_time: optional_datetime(object, "completionStartTime")?,
            request_duration_ms: optional_u64(object, "request_duration_ms")
                .unwrap_or(duration_from_time),
            model: optional_string(object, "model").unwrap_or_else(|| "unknown".into()),
            model_id: optional_string(object, "model_id"),
            model_group: optional_string(object, "model_group"),
            provider: optional_string(object, "custom_llm_provider"),
            user_id: optional_string(object, "user"),
            team_id: optional_string(object, "team_id"),
            organization_id: optional_string(object, "organization_id"),
            status: optional_string(object, "status").unwrap_or_else(|| "success".into()),
            cache_hit: optional_bool(object, "cache_hit").unwrap_or(false),
            metadata,
        })
    }
}

fn required_string(object: &Map<String, Value>, key: &str) -> Result<String, ApiError> {
    optional_string(object, key)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::Contract(format!("缺少必要欄位 {key}")))
}

fn optional_string(object: &Map<String, Value>, key: &str) -> Option<String> {
    value_as_string(object.get(key)?)
}

fn value_as_string(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

fn required_u64(object: &Map<String, Value>, key: &str) -> Result<u64, ApiError> {
    optional_u64(object, key)
        .ok_or_else(|| ApiError::Contract(format!("缺少或無法解析必要欄位 {key}")))
}

fn optional_u64(object: &Map<String, Value>, key: &str) -> Option<u64> {
    value_as_u64(object.get(key)?)
}

fn value_as_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(value) => value.as_u64(),
        Value::String(value) => value.parse().ok(),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

fn required_decimal(object: &Map<String, Value>, key: &str) -> Result<Decimal, ApiError> {
    let value = object
        .get(key)
        .ok_or_else(|| ApiError::Contract(format!("缺少必要欄位 {key}")))?;
    let source = match value {
        Value::String(value) => value.clone(),
        Value::Number(value) => value.to_string(),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => {
            return Err(ApiError::Contract(format!("無法解析必要欄位 {key}")));
        }
    };
    Decimal::from_str(&source)
        .or_else(|_| Decimal::from_scientific(&source))
        .map_err(|_| ApiError::Contract(format!("無法解析必要欄位 {key}")))
}

fn required_datetime(object: &Map<String, Value>, key: &str) -> Result<DateTime<Utc>, ApiError> {
    optional_datetime(object, key)?.ok_or_else(|| ApiError::Contract(format!("缺少必要欄位 {key}")))
}

fn optional_datetime(
    object: &Map<String, Value>,
    key: &str,
) -> Result<Option<DateTime<Utc>>, ApiError> {
    let Some(value) = object.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let source = value
        .as_str()
        .ok_or_else(|| ApiError::Contract(format!("無法解析時間欄位 {key}")))?;
    parse_datetime(source)
        .map(Some)
        .ok_or_else(|| ApiError::Contract(format!("無法解析時間欄位 {key}")))
}

fn parse_datetime(source: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(source)
        .map(|value| value.with_timezone(&Utc))
        .ok()
        .or_else(|| {
            ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f"]
                .iter()
                .find_map(|format| NaiveDateTime::parse_from_str(source, format).ok())
                .map(|value| value.and_utc())
        })
}

fn optional_bool(object: &Map<String, Value>, key: &str) -> Option<bool> {
    match object.get(key)? {
        Value::Bool(value) => Some(*value),
        Value::String(value) if value.eq_ignore_ascii_case("true") => Some(true),
        Value::String(value) if value.eq_ignore_ascii_case("false") => Some(false),
        Value::Number(value) => value.as_u64().map(|number| number != 0),
        Value::Null | Value::String(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

fn safe_metadata(value: Option<&Value>) -> SafeMetadata {
    let parsed;
    let object = match value {
        Some(Value::Object(object)) => Some(object),
        Some(Value::String(source)) => {
            parsed = serde_json::from_str::<Value>(source).ok();
            parsed.as_ref().and_then(Value::as_object)
        }
        Some(Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_)) | None => None,
    };
    let Some(object) = object else {
        return SafeMetadata::default();
    };

    let error_code = object
        .get("error_information")
        .and_then(Value::as_object)
        .and_then(|error| error.get("error_code"))
        .and_then(value_as_string);
    SafeMetadata {
        key_alias: optional_string(object, "user_api_key_alias"),
        team_alias: optional_string(object, "user_api_key_team_alias"),
        user_email: optional_string(object, "user_api_key_user_email"),
        organization_alias: optional_string(object, "user_api_key_org_alias"),
        key_deleted: None,
        selected: BTreeMap::new(),
        error_code,
        retry_count: optional_u64(object, "retry_count")
            .or_else(|| optional_u64(object, "num_retries"))
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or_default(),
        litellm_overhead_ms: optional_u64(object, "litellm_overhead_time_ms").or_else(|| {
            object
                .get("litellm_overhead_time")
                .and_then(value_as_decimal)
                .filter(|seconds| !seconds.is_sign_negative())
                .and_then(|seconds| (seconds * Decimal::from(1000)).round().to_u64())
        }),
    }
}

fn value_as_decimal(value: &Value) -> Option<Decimal> {
    match value {
        Value::String(value) => Decimal::from_str(value)
            .or_else(|_| Decimal::from_scientific(value))
            .ok(),
        Value::Number(value) => {
            let source = value.to_string();
            Decimal::from_str(&source)
                .or_else(|_| Decimal::from_scientific(&source))
                .ok()
        }
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use chrono::TimeZone;
    use serde_json::json;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    use super::*;

    fn range() -> UtcRange {
        UtcRange::new(
            Utc.with_ymd_and_hms(2026, 7, 22, 16, 0, 0)
                .single()
                .expect("valid start"),
            Utc.with_ymd_and_hms(2026, 7, 23, 16, 0, 0)
                .single()
                .expect("valid end"),
        )
        .expect("valid range")
    }

    fn options() -> ClientOptions {
        ClientOptions {
            retry_delay: Duration::ZERO,
            request_attempts: 1,
            snapshot_attempts: 1,
            page_size: 2,
            ..ClientOptions::default()
        }
    }

    fn log(request_id: &str, start_time: &str) -> Value {
        json!({
            "request_id": request_id,
            "spend": "0.00000123",
            "total_tokens": 42,
            "prompt_tokens": 30,
            "completion_tokens": 12,
            "startTime": start_time,
            "endTime": "2026-07-23T00:00:01.250Z",
            "completionStartTime": "2026-07-23T00:00:00.250Z",
            "model": "openai/gpt-5",
            "status": "success",
            "cache_hit": false,
            "metadata": {
                "user_api_key_alias": "class-a",
                "prompt": "must not be retained"
            },
            "messages": [{"content": "must not be retained"}],
            "response": {"content": "must not be retained"}
        })
    }

    fn client(server: &MockServer) -> LiteLlmClient {
        LiteLlmClient::new(&server.uri(), "sk-synthetic-test", options()).expect("valid client")
    }

    #[tokio::test]
    async fn fetches_and_validates_all_pages_twice() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/spend/logs/v2"))
            .and(query_param("page", "1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [log("req-1", "2026-07-23T00:00:00Z"), log("req-2", "2026-07-23T01:00:00Z")],
                "total": 3,
                "page": 1,
                "page_size": 2,
                "total_pages": 2
            })))
            .expect(2)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/spend/logs/v2"))
            .and(query_param("page", "2"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [log("req-3", "2026-07-23T02:00:00Z")],
                "total": 3,
                "page": 2,
                "page_size": 2,
                "total_pages": 2
            })))
            .expect(2)
            .mount(&server)
            .await;

        let records = client(&server)
            .fetch_spend_logs(range())
            .await
            .expect("stable snapshot");

        assert_eq!(records.len(), 3);
        assert_eq!(records[0].metadata.key_alias.as_deref(), Some("class-a"));
        assert_eq!(records[0].ttft_ms(), Some(250));
        let serialized = serde_json::to_string(&records).expect("serializable");
        assert!(!serialized.contains("must not be retained"));
        assert!(!serialized.contains("api_key"));
    }

    #[tokio::test]
    async fn accepts_empty_snapshot() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/spend/logs/v2"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [],
                "total": 0,
                "page": 1,
                "page_size": 2,
                "total_pages": 0
            })))
            .expect(2)
            .mount(&server)
            .await;

        let records = client(&server)
            .fetch_spend_logs(range())
            .await
            .expect("empty snapshot");
        assert_eq!(records.len(), 0);
    }

    #[tokio::test]
    async fn excludes_exact_right_boundary() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [log("req-boundary", "2026-07-23T16:00:00Z")],
                "total": 1,
                "page": 1,
                "page_size": 2,
                "total_pages": 1
            })))
            .expect(2)
            .mount(&server)
            .await;

        let records = client(&server)
            .fetch_spend_logs(range())
            .await
            .expect("stable snapshot");
        assert_eq!(records.len(), 0);
    }

    #[tokio::test]
    async fn maps_authentication_and_permission_failures() {
        for (status, expected) in [(401, "認證失敗"), (403, "權限不足")] {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .respond_with(ResponseTemplate::new(status))
                .mount(&server)
                .await;
            let error = client(&server)
                .fetch_spend_logs(range())
                .await
                .expect_err("request should fail");
            assert!(error.to_string().contains(expected));
        }
    }

    #[tokio::test]
    async fn maps_rate_limit_and_server_failures_without_response_body() {
        for status in [429, 503] {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .respond_with(
                    ResponseTemplate::new(status)
                        .set_body_string("secret response content must not surface"),
                )
                .mount(&server)
                .await;
            let error = client(&server)
                .fetch_spend_logs(range())
                .await
                .expect_err("request should fail");
            assert!(!error.to_string().contains("secret response content"));
        }
    }

    #[tokio::test]
    async fn retries_transient_status_then_completes_stable_snapshot() {
        #[derive(Clone)]
        struct TransientThenSuccess {
            calls: Arc<AtomicUsize>,
        }

        impl Respond for TransientThenSuccess {
            fn respond(&self, _request: &Request) -> ResponseTemplate {
                if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    ResponseTemplate::new(429)
                } else {
                    ResponseTemplate::new(200).set_body_json(json!({
                        "data": [log("req-retried", "2026-07-23T00:00:00Z")],
                        "total": 1,
                        "page": 1,
                        "page_size": 2,
                        "total_pages": 1
                    }))
                }
            }
        }

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(TransientThenSuccess {
                calls: Arc::new(AtomicUsize::new(0)),
            })
            .mount(&server)
            .await;
        let mut retry_options = options();
        retry_options.request_attempts = 2;
        let client = LiteLlmClient::new(&server.uri(), "sk-synthetic-test", retry_options)
            .expect("valid client");
        let records = client
            .fetch_spend_logs(range())
            .await
            .expect("retry should recover");
        assert_eq!(records[0].request_id, "req-retried");
    }

    #[tokio::test]
    async fn reports_request_timeout() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(Duration::from_millis(50))
                    .set_body_json(json!({
                        "data": [],
                        "total": 0,
                        "page": 1,
                        "page_size": 2,
                        "total_pages": 0
                    })),
            )
            .mount(&server)
            .await;
        let mut timeout_options = options();
        timeout_options.timeout = Duration::from_millis(5);
        let client = LiteLlmClient::new(&server.uri(), "sk-synthetic-test", timeout_options)
            .expect("valid client");
        assert!(matches!(
            client.fetch_spend_logs(range()).await,
            Err(ApiError::Transport(_))
        ));
    }

    #[tokio::test]
    async fn rejects_malformed_json_and_missing_required_fields() {
        let malformed = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_string("{"))
            .mount(&malformed)
            .await;
        assert!(matches!(
            client(&malformed).fetch_spend_logs(range()).await,
            Err(ApiError::MalformedJson(_))
        ));

        let missing = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [{"request_id": "req-missing"}],
                "total": 1,
                "page": 1,
                "page_size": 2,
                "total_pages": 1
            })))
            .mount(&missing)
            .await;
        assert!(matches!(
            client(&missing).fetch_spend_logs(range()).await,
            Err(ApiError::Contract(_))
        ));
    }

    #[tokio::test]
    async fn rejects_duplicate_request_ids() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [log("req-duplicate", "2026-07-23T00:00:00Z"), log("req-duplicate", "2026-07-23T00:00:01Z")],
                "total": 2,
                "page": 1,
                "page_size": 2,
                "total_pages": 1
            })))
            .mount(&server)
            .await;
        assert!(matches!(
            client(&server).fetch_spend_logs(range()).await,
            Err(ApiError::SnapshotChanged)
        ));
    }

    #[derive(Clone)]
    struct ChangingSnapshot {
        calls: Arc<AtomicUsize>,
    }

    impl Respond for ChangingSnapshot {
        fn respond(&self, _request: &Request) -> ResponseTemplate {
            let request_id = if self.calls.fetch_add(1, Ordering::SeqCst) % 2 == 0 {
                "req-first"
            } else {
                "req-second"
            };
            ResponseTemplate::new(200).set_body_json(json!({
                "data": [log(request_id, "2026-07-23T00:00:00Z")],
                "total": 1,
                "page": 1,
                "page_size": 2,
                "total_pages": 1
            }))
        }
    }

    #[tokio::test]
    async fn aborts_when_data_changes_between_snapshot_reads() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ChangingSnapshot {
                calls: Arc::new(AtomicUsize::new(0)),
            })
            .mount(&server)
            .await;

        assert!(matches!(
            client(&server).fetch_spend_logs(range()).await,
            Err(ApiError::SnapshotChanged)
        ));
    }

    #[test]
    fn debug_output_redacts_api_key() {
        let client = LiteLlmClient::new(
            "https://litellm.example.com",
            "sk-should-never-appear",
            options(),
        )
        .expect("valid client");
        let debug = format!("{client:?}");
        assert!(debug.contains("[REDACTED]"));
        assert!(!debug.contains("sk-should-never-appear"));
    }
}
