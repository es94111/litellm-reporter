//! 自包含 HTML 報表。

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::report::{Metrics, Report};

const REPORT_CSS: &str = include_str!("../assets/report.css");
const REPORT_JS: &str = include_str!("../assets/report.js");
const DEFAULT_SLO: &str = include_str!("../assets/default-slo.json");

/// 報表使用的 SLO 門檻。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SloConfig {
    pub p95_latency_ms: u64,
    pub p95_ttft_ms: u64,
    #[serde(with = "rust_decimal::serde::str")]
    pub failure_rate_percent: Decimal,
    pub p95_litellm_overhead_ms: u64,
}

impl SloConfig {
    /// 解析編譯進執行檔的預設 SLO。
    ///
    /// # Errors
    ///
    /// 內建 JSON 無法解析時回傳錯誤。
    pub fn built_in() -> Result<Self, HtmlReportError> {
        Self::from_json(DEFAULT_SLO)
    }

    /// 解析自訂 SLO JSON。
    ///
    /// # Errors
    ///
    /// JSON 格式或欄位無效時回傳錯誤。
    pub fn from_json(source: &str) -> Result<Self, HtmlReportError> {
        serde_json::from_str(source).map_err(HtmlReportError::Slo)
    }
}

/// HTML 產生錯誤。
#[derive(Debug, Error)]
pub enum HtmlReportError {
    #[error("SLO 設定不是有效 JSON")]
    Slo(#[source] serde_json::Error),
    #[error("報表資料無法編碼成 JSON")]
    Json(#[source] serde_json::Error),
}

/// 產生單一、自包含且無外部資源的 HTML 報表。
///
/// # Errors
///
/// 報表 JSON 無法序列化時回傳錯誤。
pub fn render_html(report: &Report, slo: &SloConfig) -> Result<String, HtmlReportError> {
    let data = serde_json::to_string(&serde_json::json!({
        "report": report,
        "slo": slo
    }))
    .map_err(HtmlReportError::Json)?;
    let overview = &report.overview;
    let title = format!("LiteLLM 用量報表 {}", report.info.day);

    Ok(format!(
        r#"<!doctype html>
<html lang="zh-Hant-TW">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light">
<title>{title}</title>
<style>{css}</style>
</head>
<body>
<main class="shell">
  <header class="masthead">
    <div class="brand">
      <div class="brand-mark" aria-hidden="true">LR</div>
      <div>
        <h1>LiteLLM 用量報表</h1>
        <p class="subtitle">成本、效能與可靠度的單日快照</p>
      </div>
    </div>
    <p class="meta">
      <span>報表日期 {day} · {timezone}</span>
      <span>UTC {start_utc} 至 {end_utc}</span>
      <span>產生時間 {generated_at}</span>
    </p>
  </header>

  <section class="overview-grid" aria-label="總覽指標">
    {overview_cards}
  </section>

  <section class="slo-grid" aria-label="SLO 狀態">
    {slo_cards}
  </section>

  <div class="toolbar">
    <div class="tabs" role="tablist" aria-label="報表資料表">
      <button class="tab" id="tab-keys" role="tab" aria-controls="panel-keys" aria-selected="true">Virtual Key</button>
      <button class="tab" id="tab-users" role="tab" aria-controls="panel-users" aria-selected="false" tabindex="-1">使用者</button>
      <button class="tab" id="tab-models" role="tab" aria-controls="panel-models" aria-selected="false" tabindex="-1">模型</button>
      <button class="tab" id="tab-slow" role="tab" aria-controls="panel-slow" aria-selected="false" tabindex="-1">最慢請求</button>
    </div>
    <label>
      <span class="metric-label">篩選目前資料表</span>
      <input class="filter" type="search" placeholder="輸入 Alias、使用者或模型" data-table-filter>
    </label>
  </div>

  {key_panel}
  {user_panel}
  {model_panel}
  {slow_panel}

  <footer class="footer">
    <span>由 litellm-reporter {version} 產生</span>
    <span>本檔案不含 API Key、Prompt、Response 或完整 Metadata</span>
  </footer>
</main>
<script id="report-data" type="application/json">{data}</script>
<script>{js}</script>
</body>
</html>
"#,
        title = escape_html(&title),
        css = REPORT_CSS,
        day = report.info.day,
        timezone = escape_html(&report.info.timezone),
        start_utc = report.info.start_utc.to_rfc3339(),
        end_utc = report.info.end_utc.to_rfc3339(),
        generated_at = report.info.generated_at.to_rfc3339(),
        overview_cards = overview_cards(overview),
        slo_cards = slo_cards(overview, slo),
        key_panel = virtual_key_panel(report),
        user_panel = user_panel(report),
        model_panel = model_panel(report),
        slow_panel = slow_panel(report),
        version = env!("CARGO_PKG_VERSION"),
        data = escape_json_for_script(&data),
        js = REPORT_JS
    ))
}

fn overview_cards(metrics: &Metrics) -> String {
    [
        card("總成本", &format!("${}", metrics.cost)),
        card("請求數", &metrics.requests.to_string()),
        card("總 Token", &metrics.total_tokens.to_string()),
        card("失敗率", &format!("{}%", metrics.failure_rate_percent)),
        card("P95 延遲", &format!("{} ms", metrics.p95_latency_ms)),
        card("尖峰並行", &metrics.peak_concurrency.to_string()),
    ]
    .join("")
}

fn card(label: &str, value: &str) -> String {
    format!(
        r#"<article class="metric"><span class="metric-label">{}</span><strong class="metric-value">{}</strong></article>"#,
        escape_html(label),
        escape_html(value)
    )
}

fn slo_cards(metrics: &Metrics, slo: &SloConfig) -> String {
    [
        slo_card("P95 延遲", metrics.p95_latency_ms, slo.p95_latency_ms, "ms"),
        slo_card(
            "P95 TTFT",
            metrics.p95_ttft_ms.unwrap_or_default(),
            slo.p95_ttft_ms,
            "ms",
        ),
        slo_decimal_card(
            "失敗率",
            metrics.failure_rate_percent,
            slo.failure_rate_percent,
        ),
        slo_card(
            "P95 LiteLLM overhead",
            metrics.p95_litellm_overhead_ms.unwrap_or_default(),
            slo.p95_litellm_overhead_ms,
            "ms",
        ),
    ]
    .join("")
}

fn slo_card(label: &str, actual: u64, target: u64, unit: &str) -> String {
    let breached = actual > target;
    let status = if breached { "超標" } else { "符合" };
    let class = if breached {
        "status is-breach"
    } else {
        "status"
    };
    format!(
        r#"<article class="slo"><span><span class="slo-label">{}</span><strong>{} {} / {} {}</strong></span><span class="{}">{}</span></article>"#,
        escape_html(label),
        actual,
        escape_html(unit),
        target,
        escape_html(unit),
        class,
        status
    )
}

fn slo_decimal_card(label: &str, actual: Decimal, target: Decimal) -> String {
    let breached = actual > target;
    let status = if breached { "超標" } else { "符合" };
    let class = if breached {
        "status is-breach"
    } else {
        "status"
    };
    format!(
        r#"<article class="slo"><span><span class="slo-label">{}</span><strong>{}% / {}%</strong></span><span class="{}">{}</span></article>"#,
        escape_html(label),
        actual,
        target,
        class,
        status
    )
}

#[allow(clippy::format_collect)]
fn virtual_key_panel(report: &Report) -> String {
    let rows = report
        .virtual_keys
        .iter()
        .map(|row| {
            let search = format!(
                "{} {} {} {}",
                row.key_alias,
                row.user_email.as_deref().unwrap_or_default(),
                row.user_id.as_deref().unwrap_or_default(),
                row.team_alias.as_deref().unwrap_or_default()
            );
            format!(
                r#"<tr data-search="{search}"><td data-value="{rank}">{rank}</td><td data-value="{alias}">{alias}</td><td>{user}</td><td>{team}</td>{metrics}</tr>"#,
                search = escape_html(&search.to_lowercase()),
                rank = row.rank,
                alias = escape_html(&row.key_alias),
                user = escape_html(
                    row.user_email
                        .as_deref()
                        .or(row.user_id.as_deref())
                        .unwrap_or("未識別")
                ),
                team = escape_html(
                    row.team_alias
                        .as_deref()
                        .or(row.team_id.as_deref())
                        .unwrap_or("未識別")
                ),
                metrics = metrics_cells(&row.metrics)
            )
        })
        .collect::<String>();
    panel(
        "panel-keys",
        "tab-keys",
        "Virtual Key 排行",
        "依成本排序，身分欄位由 active 與 deleted Key 補強。",
        &["#", "Alias", "使用者", "團隊"],
        &rows,
        report.virtual_keys.is_empty(),
        false,
    )
}

#[allow(clippy::format_collect)]
fn user_panel(report: &Report) -> String {
    let rows = report
        .users
        .iter()
        .map(|row| {
            let search = format!(
                "{} {} {}",
                row.user,
                row.user_email.as_deref().unwrap_or_default(),
                row.user_id.as_deref().unwrap_or_default()
            );
            format!(
                r#"<tr data-search="{search}"><td data-value="{rank}">{rank}</td><td data-value="{user}">{user}</td><td>{id}</td>{metrics}</tr>"#,
                search = escape_html(&search.to_lowercase()),
                rank = row.rank,
                user = escape_html(&row.user),
                id = escape_html(row.user_id.as_deref().unwrap_or("")),
                metrics = metrics_cells(&row.metrics)
            )
        })
        .collect::<String>();
    panel(
        "panel-users",
        "tab-users",
        "使用者排行",
        "優先以 Email 顯示，沒有 Email 時使用 User ID。",
        &["#", "使用者", "User ID"],
        &rows,
        report.users.is_empty(),
        true,
    )
}

#[allow(clippy::format_collect)]
fn model_panel(report: &Report) -> String {
    let rows = report
        .models
        .iter()
        .map(|row| {
            let search = format!(
                "{} {}",
                row.model,
                row.provider.as_deref().unwrap_or_default()
            );
            format!(
                r#"<tr data-search="{search}"><td data-value="{rank}">{rank}</td><td data-value="{model}">{model}</td><td>{provider}</td>{metrics}</tr>"#,
                search = escape_html(&search.to_lowercase()),
                rank = row.rank,
                model = escape_html(&row.model),
                provider = escape_html(row.provider.as_deref().unwrap_or("")),
                metrics = metrics_cells(&row.metrics)
            )
        })
        .collect::<String>();
    panel(
        "panel-models",
        "tab-models",
        "模型排行",
        "模型成本與效能指標使用相同的請求集合計算。",
        &["#", "模型", "Provider"],
        &rows,
        report.models.is_empty(),
        true,
    )
}

#[allow(clippy::format_collect)]
fn slow_panel(report: &Report) -> String {
    let rows = report
        .slow_requests
        .iter()
        .map(|row| {
            let search = format!(
                "{} {} {} {}",
                row.request_id, row.key_alias, row.user, row.model
            );
            format!(
                r#"<tr data-search="{search}"><td data-value="{rank}">{rank}</td><td data-value="{request_id}">{request_id}</td><td>{start}</td><td>{alias}</td><td>{user}</td><td>{model}</td><td>{status}</td><td data-value="{cost}">${cost}</td><td data-value="{latency}">{latency}</td><td data-value="{ttft}">{ttft}</td></tr>"#,
                search = escape_html(&search.to_lowercase()),
                rank = row.rank,
                request_id = escape_html(&row.request_id),
                start = row.start_time.to_rfc3339(),
                alias = escape_html(&row.key_alias),
                user = escape_html(&row.user),
                model = escape_html(&row.model),
                status = escape_html(&row.status),
                cost = row.cost,
                latency = row.latency_ms,
                ttft = row.ttft_ms.map(|value| value.to_string()).unwrap_or_default()
            )
        })
        .collect::<String>();
    panel_custom(
        "panel-slow",
        "tab-slow",
        "最慢請求",
        "最多列出 100 筆，延遲相同時依 Request ID 排序。",
        &[
            "#",
            "Request ID",
            "開始時間",
            "Alias",
            "使用者",
            "模型",
            "狀態",
            "成本",
            "延遲 ms",
            "TTFT ms",
        ],
        &rows,
        report.slow_requests.is_empty(),
        true,
    )
}

fn metrics_cells(metrics: &Metrics) -> String {
    format!(
        r#"<td data-value="{cost}">${cost}</td><td data-value="{requests}">{requests}</td><td data-value="{tokens}">{tokens}</td><td data-value="{failure}">{failure}%</td><td data-value="{latency}">{latency}</td><td data-value="{ttft}">{ttft}</td><td data-value="{cache}">{cache}%</td><td data-value="{retries}">{retries}</td><td data-value="{peak}">{peak}</td>"#,
        cost = metrics.cost,
        requests = metrics.requests,
        tokens = metrics.total_tokens,
        failure = metrics.failure_rate_percent,
        latency = metrics.p95_latency_ms,
        ttft = metrics.p95_ttft_ms.unwrap_or_default(),
        cache = metrics.cache_hit_rate_percent,
        retries = metrics.retries,
        peak = metrics.peak_concurrency
    )
}

#[allow(clippy::too_many_arguments)]
fn panel(
    id: &str,
    labelled_by: &str,
    title: &str,
    copy: &str,
    identity_headers: &[&str],
    rows: &str,
    empty: bool,
    hidden: bool,
) -> String {
    let mut headers = identity_headers.to_vec();
    headers.extend([
        "成本",
        "請求",
        "Token",
        "失敗率",
        "P95 延遲",
        "P95 TTFT",
        "Cache Hit",
        "重試",
        "尖峰並行",
    ]);
    panel_custom(id, labelled_by, title, copy, &headers, rows, empty, hidden)
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::format_collect)]
fn panel_custom(
    id: &str,
    labelled_by: &str,
    title: &str,
    copy: &str,
    headers: &[&str],
    rows: &str,
    empty: bool,
    hidden: bool,
) -> String {
    let header = headers
        .iter()
        .enumerate()
        .map(|(index, label)| {
            format!(
                r#"<th scope="col"><button class="sort-button" data-column="{index}" data-numeric="{numeric}">{label}</button></th>"#,
                numeric = index != 1 && *label != "開始時間" && *label != "Alias" && *label != "使用者" && *label != "模型" && *label != "Provider" && *label != "User ID" && *label != "Request ID" && *label != "團隊" && *label != "狀態",
                label = escape_html(label)
            )
        })
        .collect::<String>();
    let body = if empty {
        format!(
            r#"<tr class="empty-row"><td colspan="{}">此區間沒有資料</td></tr>"#,
            headers.len()
        )
    } else {
        rows.to_owned()
    };
    let hidden_attribute = if hidden { " hidden" } else { "" };
    format!(
        r#"<section class="panel" id="{id}" role="tabpanel" aria-labelledby="{labelled_by}"{hidden_attribute}><div class="panel-heading"><h2>{title}</h2><p class="section-copy">{copy}</p></div><div class="table-frame"><table><thead><tr>{header}</tr></thead><tbody>{body}</tbody></table></div></section>"#,
        id = escape_html(id),
        labelled_by = escape_html(labelled_by),
        title = escape_html(title),
        copy = escape_html(copy)
    )
}

/// HTML 文字與屬性跳脫。
#[must_use]
pub fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn escape_json_for_script(value: &str) -> String {
    value
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use super::*;
    use crate::report::{Metrics, ModelRow, ReportInfo};

    fn report(model: &str) -> Report {
        Report {
            info: ReportInfo {
                day: chrono::NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid day"),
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
                    .expect("valid generated"),
            },
            overview: Metrics::default(),
            virtual_keys: vec![],
            users: vec![],
            models: vec![ModelRow {
                rank: 1,
                model: model.into(),
                provider: None,
                metrics: Metrics::default(),
            }],
            slow_requests: vec![],
        }
    }

    #[test]
    fn built_in_slo_is_valid() {
        let slo = SloConfig::built_in().expect("valid built-in SLO");
        assert_eq!(slo.p95_latency_ms, 10_000);
        assert_eq!(slo.failure_rate_percent, Decimal::from(5));
    }

    #[test]
    fn output_is_self_contained_and_interactive() {
        let html = render_html(
            &report("model-a"),
            &SloConfig::built_in().expect("valid SLO"),
        )
        .expect("valid HTML");
        assert!(html.contains("<style>"));
        assert!(html.contains("<script>"));
        assert!(html.contains("role=\"tablist\""));
        assert!(!html.contains("src=\"http"));
        assert!(!html.contains("href=\"http"));
    }

    #[test]
    fn escapes_html_and_script_json_contexts() {
        let malicious = "</script><img src=x onerror=alert(1)>";
        let html = render_html(
            &report(malicious),
            &SloConfig::built_in().expect("valid SLO"),
        )
        .expect("valid HTML");
        assert!(!html.contains(malicious));
        assert!(html.contains("&lt;/script&gt;"));
        assert!(html.contains("\\u003c/script\\u003e"));
    }
}
