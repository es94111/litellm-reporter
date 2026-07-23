//! Virtual Key 與使用者身分補強。

use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::api::{ApiError, LiteLlmClient, SpendLog};

/// 一筆可安全納入報表的身分資料。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Identity {
    pub key_alias: Option<String>,
    pub user_id: Option<String>,
    pub user_email: Option<String>,
    pub team_id: Option<String>,
    pub team_alias: Option<String>,
    pub organization_id: Option<String>,
    pub organization_alias: Option<String>,
    pub selected_metadata: BTreeMap<String, String>,
    pub deleted: bool,
}

/// 以 `LiteLLM` Key Hash 索引的身分集合。
#[derive(Clone, Default)]
pub struct IdentityIndex {
    by_key_hash: BTreeMap<String, Identity>,
}

impl fmt::Debug for IdentityIndex {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("IdentityIndex")
            .field("identity_count", &self.by_key_hash.len())
            .finish()
    }
}

impl IdentityIndex {
    /// 身分筆數。
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_key_hash.len()
    }

    /// 是否沒有任何身分。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_key_hash.is_empty()
    }

    /// 將 Key List 資料補入 Spend Log；Spend Log 原有值永遠優先。
    pub fn enrich(&self, records: &mut [SpendLog]) {
        for record in records {
            let Some(key_hash) = record.api_key_hash.as_deref() else {
                continue;
            };
            let Some(identity) = self.by_key_hash.get(key_hash) else {
                continue;
            };
            fill(&mut record.metadata.key_alias, identity.key_alias.as_ref());
            fill(
                &mut record.metadata.user_email,
                identity.user_email.as_ref(),
            );
            fill(
                &mut record.metadata.team_alias,
                identity.team_alias.as_ref(),
            );
            fill(
                &mut record.metadata.organization_alias,
                identity.organization_alias.as_ref(),
            );
            fill(&mut record.user_id, identity.user_id.as_ref());
            fill(&mut record.team_id, identity.team_id.as_ref());
            fill(
                &mut record.organization_id,
                identity.organization_id.as_ref(),
            );
            record.metadata.key_deleted = Some(identity.deleted);
            for (key, value) in &identity.selected_metadata {
                record
                    .metadata
                    .selected
                    .entry(key.clone())
                    .or_insert_with(|| value.clone());
            }
        }
    }

    fn insert(&mut self, key_hash: String, identity: Identity) {
        match self.by_key_hash.get(&key_hash) {
            Some(existing) if !existing.deleted || identity.deleted => {}
            Some(_) | None => {
                self.by_key_hash.insert(key_hash, identity);
            }
        }
    }
}

#[derive(Debug, Deserialize)]
struct KeyListEnvelope {
    keys: Vec<Value>,
    total_count: Option<u64>,
    current_page: Option<u32>,
    total_pages: Option<u32>,
}

impl LiteLlmClient {
    /// 讀取 active 與 deleted Key，建立身分索引。
    ///
    /// `metadata_fields` 只接受非敏感的頂層純量欄位名稱。
    ///
    /// # Errors
    ///
    /// 欄位名稱、HTTP、JSON 或分頁契約無效時回傳錯誤。
    pub async fn fetch_identity_index(
        &self,
        metadata_fields: &[String],
    ) -> Result<IdentityIndex, ApiError> {
        validate_metadata_fields(metadata_fields)?;
        let mut index = IdentityIndex::default();
        self.fetch_key_state(false, metadata_fields, &mut index)
            .await?;
        self.fetch_key_state(true, metadata_fields, &mut index)
            .await?;
        Ok(index)
    }

    async fn fetch_key_state(
        &self,
        deleted: bool,
        metadata_fields: &[String],
        index: &mut IdentityIndex,
    ) -> Result<(), ApiError> {
        let mut page = 1;
        let mut expected_total = None;
        let mut expected_pages = None;
        let mut observed = 0_u64;

        loop {
            let envelope = self.fetch_key_page(page, deleted).await?;
            let total = envelope.total_count.unwrap_or_default();
            let pages = envelope.total_pages.unwrap_or_default();
            if envelope.current_page.unwrap_or(page) != page {
                return Err(ApiError::Contract("Key List 回應頁次與請求頁次不同".into()));
            }
            if let Some(expected) = expected_total {
                if expected != total {
                    return Err(ApiError::Contract(
                        "Key List 分頁期間 total_count 改變".into(),
                    ));
                }
            } else {
                expected_total = Some(total);
                expected_pages = Some(pages);
            }
            if expected_pages != Some(pages) {
                return Err(ApiError::Contract(
                    "Key List 分頁期間 total_pages 改變".into(),
                ));
            }

            observed += u64::try_from(envelope.keys.len())
                .map_err(|_| ApiError::Contract("Key List 單頁筆數超出支援範圍".into()))?;
            for value in &envelope.keys {
                let (key_hash, identity) = parse_identity(value, deleted, metadata_fields)?;
                index.insert(key_hash, identity);
            }

            if page >= pages {
                break;
            }
            page += 1;
        }
        if observed != expected_total.unwrap_or_default() {
            return Err(ApiError::Contract(
                "Key List 累計筆數與 total_count 不符".into(),
            ));
        }
        Ok(())
    }

    async fn fetch_key_page(&self, page: u32, deleted: bool) -> Result<KeyListEnvelope, ApiError> {
        let mut query = vec![
            ("page", page.to_string()),
            ("size", self.page_size().to_string()),
            ("return_full_object", "true".into()),
            ("expand", "user".into()),
        ];
        if deleted {
            query.push(("status", "deleted".into()));
        }
        let value = self
            .authenticated_get_json(self.key_list_url(), &query)
            .await?;
        serde_json::from_value(value)
            .map_err(|error| ApiError::Contract(format!("無法解析 Key List 回應：{error}")))
    }
}

fn validate_metadata_fields(fields: &[String]) -> Result<(), ApiError> {
    const SENSITIVE_FRAGMENTS: [&str; 5] = ["key", "token", "authorization", "password", "secret"];
    for field in fields {
        let normalized = field.trim().to_ascii_lowercase();
        if normalized.is_empty()
            || normalized.contains('.')
            || SENSITIVE_FRAGMENTS
                .iter()
                .any(|fragment| normalized.contains(fragment))
        {
            return Err(ApiError::Contract(format!(
                "Metadata 欄位名稱不允許：{field}"
            )));
        }
    }
    Ok(())
}

fn parse_identity(
    value: &Value,
    deleted: bool,
    metadata_fields: &[String],
) -> Result<(String, Identity), ApiError> {
    let object = value
        .as_object()
        .ok_or_else(|| ApiError::Contract("Key List 項目必須是 JSON Object".into()))?;
    let key_hash = object
        .get("token")
        .and_then(scalar_string)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::Contract("Key List 項目缺少 token hash".into()))?;
    let user = object.get("user").and_then(Value::as_object);
    let metadata = object.get("metadata").and_then(Value::as_object);
    let selected_metadata = metadata_fields
        .iter()
        .filter_map(|metadata_field| {
            metadata
                .and_then(|metadata| metadata.get(metadata_field))
                .and_then(scalar_string)
                .map(|value| (metadata_field.clone(), value))
        })
        .collect();

    Ok((
        key_hash,
        Identity {
            key_alias: field(object, "key_alias"),
            user_id: field(object, "user_id")
                .or_else(|| user.and_then(|user| field(user, "user_id"))),
            user_email: field(object, "user_email")
                .or_else(|| user.and_then(|user| field(user, "user_email"))),
            team_id: field(object, "team_id"),
            team_alias: field(object, "team_alias"),
            organization_id: field(object, "organization_id").or_else(|| field(object, "org_id")),
            organization_alias: field(object, "organization_alias"),
            selected_metadata,
            deleted,
        },
    ))
}

fn field(object: &Map<String, Value>, name: &str) -> Option<String> {
    object.get(name).and_then(scalar_string)
}

fn scalar_string(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

fn fill(target: &mut Option<String>, source: Option<&String>) {
    if target.as_ref().is_none_or(String::is_empty) {
        target.clone_from(&source.cloned());
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;
    use wiremock::matchers::{method, path, query_param, query_param_is_missing};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::api::{ClientOptions, SpendLog};

    fn options() -> ClientOptions {
        ClientOptions {
            retry_delay: Duration::ZERO,
            request_attempts: 1,
            snapshot_attempts: 1,
            page_size: 100,
            ..ClientOptions::default()
        }
    }

    fn spend_log() -> SpendLog {
        SpendLog::try_from(json!({
            "request_id": "req-1",
            "api_key": "hashed-token",
            "spend": "0.125",
            "total_tokens": 12,
            "startTime": "2026-07-23T00:00:00Z",
            "endTime": "2026-07-23T00:00:01Z",
            "user": "spend-user",
            "metadata": {"user_api_key_alias": "spend-alias"}
        }))
        .expect("valid spend log")
    }

    #[tokio::test]
    async fn reads_active_and_deleted_keys_and_enriches_missing_values() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/key/list"))
            .and(query_param_is_missing("status"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "keys": [{
                    "token": "hashed-token",
                    "key_alias": "active-alias",
                    "user_id": "key-user",
                    "team_id": "team-1",
                    "team_alias": "Team One",
                    "organization_id": "org-1",
                    "organization_alias": "Org One",
                    "metadata": {"course": "rust", "secret_note": "blocked"},
                    "user": {"user_email": "student@example.com"}
                }],
                "total_count": 1,
                "current_page": 1,
                "total_pages": 1
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/key/list"))
            .and(query_param("status", "deleted"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "keys": [{
                    "token": "deleted-hash",
                    "key_alias": "deleted-alias",
                    "user_id": "deleted-user"
                }],
                "total_count": 1,
                "current_page": 1,
                "total_pages": 1
            })))
            .expect(1)
            .mount(&server)
            .await;

        let client =
            LiteLlmClient::new(&server.uri(), "sk-synthetic", options()).expect("valid client");
        let index = client
            .fetch_identity_index(&["course".into()])
            .await
            .expect("identity index");
        assert_eq!(index.len(), 2);
        assert!(!format!("{index:?}").contains("hashed-token"));

        let mut records = vec![spend_log()];
        index.enrich(&mut records);
        let record = &records[0];
        assert_eq!(record.metadata.key_alias.as_deref(), Some("spend-alias"));
        assert_eq!(record.user_id.as_deref(), Some("spend-user"));
        assert_eq!(record.team_id.as_deref(), Some("team-1"));
        assert_eq!(
            record.metadata.user_email.as_deref(),
            Some("student@example.com")
        );
        assert_eq!(
            record.metadata.selected.get("course").map(String::as_str),
            Some("rust")
        );
        assert_eq!(record.metadata.key_deleted, Some(false));
    }

    #[test]
    fn active_identity_wins_over_deleted_duplicate() {
        let mut index = IdentityIndex::default();
        index.insert(
            "same".into(),
            Identity {
                key_alias: Some("deleted".into()),
                deleted: true,
                ..Identity::default()
            },
        );
        index.insert(
            "same".into(),
            Identity {
                key_alias: Some("active".into()),
                deleted: false,
                ..Identity::default()
            },
        );
        assert_eq!(
            index.by_key_hash["same"].key_alias.as_deref(),
            Some("active")
        );
    }

    #[test]
    fn rejects_sensitive_or_nested_metadata_fields() {
        for metadata_field in ["api_key", "token_value", "authorization", "profile.name"] {
            assert!(validate_metadata_fields(&[metadata_field.into()]).is_err());
        }
        assert!(validate_metadata_fields(&["course".into()]).is_ok());
    }
}
