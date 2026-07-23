//! 自包含 HTML 報表。

use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::report::{Metrics, Report};

const REPORT_CSS: &str = include_str!("../assets/report.css");
const REPORT_JS: &str = include_str!("../assets/report.js");
const DEFAULT_SLO: &str = include_str!("../assets/default-slo.json");
const DEFAULT_USER_ID: &str = "default_user_id";
const LATENCY_WARNING_MS: u64 = 60_000;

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
    <span>本工具由 <a href="https://www.facebook.com/will.fans/">Will 保哥的技術交流中心</a> 設計與製作 | <a href="https://github.com/doggy8088/litellm-reporter">litellm-reporter</a> {version}</span>
    <span>產生時間 {generated_at}</span>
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
        card("總成本", &format!("${}", format_decimal(metrics.cost))),
        card("請求數", &format_u64(metrics.requests)),
        card("總 Token", &format_u64(metrics.total_tokens)),
        card(
            "失敗率",
            &format!("{}%", format_decimal(metrics.failure_rate_percent)),
        ),
        card(
            "P95 延遲",
            &format!("{} ms", format_u64(metrics.p95_latency_ms)),
        ),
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
        latency_slo_card("P95 延遲", metrics.p95_latency_ms, slo.p95_latency_ms, "ms"),
        latency_slo_card(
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

fn latency_slo_card(label: &str, actual: u64, target: u64, unit: &str) -> String {
    let (status, class) = if actual >= target {
        ("超標", "status is-breach")
    } else if actual >= LATENCY_WARNING_MS {
        ("警告", "status is-warning")
    } else {
        ("符合", "status")
    };
    format!(
        r#"<article class="slo"><span><span class="slo-label">{}</span><strong>{} {} / {} {}</strong></span><span class="{}">{}</span></article>"#,
        escape_html(label),
        format_u64(actual),
        escape_html(unit),
        format_u64(target),
        escape_html(unit),
        class,
        status
    )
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
        format_u64(actual),
        escape_html(unit),
        format_u64(target),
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
        format_decimal(actual),
        format_decimal(target),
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
                r#"<tr data-search="{search}"><td data-value="{rank}">{rank}</td><td data-value="{alias}">{alias}</td>{user}<td>{team}</td>{metrics}</tr>"#,
                search = escape_html(&search.to_lowercase()),
                rank = row.rank,
                alias = escape_html(&row.key_alias),
                user = user_cell(
                    row.user_email
                        .as_deref()
                        .or(row.user_id.as_deref())
                        .unwrap_or("未識別"),
                    None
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
                r#"<tr data-search="{search}"><td data-value="{rank}">{rank}</td>{user}{id}{metrics}</tr>"#,
                search = escape_html(&search.to_lowercase()),
                rank = row.rank,
                user = user_cell(&row.user, Some(&row.user)),
                id = user_cell(row.user_id.as_deref().unwrap_or(""), None),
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
                r#"<tr data-search="{search}"><td data-value="{rank}">{rank}</td><td data-value="{request_id}">{masked_request_id}</td><td>{start}</td><td>{alias}</td>{user}<td>{model}</td><td>{status}</td><td data-value="{cost}">${formatted_cost}</td><td data-value="{latency}">{formatted_latency}</td><td data-value="{ttft}">{formatted_ttft}</td></tr>"#,
                search = escape_html(&search.to_lowercase()),
                rank = row.rank,
                request_id = escape_html(&row.request_id),
                masked_request_id = escape_html(&mask_request_id(&row.request_id)),
                start = row.start_time.to_rfc3339(),
                alias = escape_html(&row.key_alias),
                user = user_cell(&row.user, None),
                model = escape_html(&row.model),
                status = escape_html(&row.status),
                cost = row.cost,
                formatted_cost = format_decimal(row.cost),
                latency = row.latency_ms,
                formatted_latency = format_u64(row.latency_ms),
                ttft = row.ttft_ms.unwrap_or_default(),
                formatted_ttft = row.ttft_ms.map(format_u64).unwrap_or_default()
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
        r#"<td data-value="{cost}">${formatted_cost}</td><td data-value="{requests}">{requests}</td><td data-value="{tokens}">{formatted_tokens}</td><td data-value="{failure}">{formatted_failure}%</td><td data-value="{latency}">{formatted_latency}</td><td data-value="{ttft}">{formatted_ttft}</td><td data-value="{cache}">{formatted_cache}%</td><td data-value="{retries}">{retries}</td><td data-value="{peak}">{peak}</td>"#,
        cost = metrics.cost,
        formatted_cost = format_decimal(metrics.cost),
        requests = metrics.requests,
        tokens = metrics.total_tokens,
        formatted_tokens = format_u64(metrics.total_tokens),
        failure = metrics.failure_rate_percent,
        formatted_failure = format_decimal(metrics.failure_rate_percent),
        latency = metrics.p95_latency_ms,
        formatted_latency = format_u64(metrics.p95_latency_ms),
        ttft = metrics.p95_ttft_ms.unwrap_or_default(),
        formatted_ttft = format_u64(metrics.p95_ttft_ms.unwrap_or_default()),
        cache = metrics.cache_hit_rate_percent,
        formatted_cache = format_decimal(metrics.cache_hit_rate_percent),
        retries = metrics.retries,
        peak = metrics.peak_concurrency
    )
}

fn format_decimal(value: Decimal) -> String {
    format!(
        "{:.2}",
        value.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
    )
}

fn format_u64(value: u64) -> String {
    let digits = value.to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, character) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).rem_euclid(3) == 0 {
            formatted.push(',');
        }
        formatted.push(character);
    }
    formatted
}

fn mask_request_id(value: &str) -> String {
    let length = value.chars().count();
    if length == 0 {
        return String::new();
    }
    let visible = if length > 8 {
        8
    } else {
        length.saturating_div(2).max(1)
    };
    let prefix = value.chars().take(visible).collect::<String>();
    format!("{prefix}{}", "•".repeat(length - visible))
}

fn user_cell(value: &str, data_value: Option<&str>) -> String {
    let data_attribute = data_value.map_or_else(String::new, |raw| {
        format!(r#" data-value="{}""#, escape_html(raw))
    });
    if value == DEFAULT_USER_ID {
        format!(r#"<td{data_attribute} title="{DEFAULT_USER_ID}">預設</td>"#)
    } else {
        format!("<td{data_attribute}>{}</td>", escape_html(value))
    }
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
        assert_eq!(slo.p95_latency_ms, 120_000);
        assert_eq!(slo.p95_ttft_ms, 120_000);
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
        assert!(html.contains(r#"href="https://www.facebook.com/will.fans/""#));
        assert!(html.contains(r#"href="https://github.com/doggy8088/litellm-reporter""#));
    }

    #[test]
    fn formats_report_values_for_display_without_changing_sort_values() {
        let metrics = Metrics {
            requests: 1_234_567,
            cost: Decimal::new(123_456, 3),
            total_tokens: 9_876_543,
            p95_latency_ms: 123_456,
            p95_ttft_ms: Some(65_432),
            failure_rate_percent: Decimal::new(12_345, 3),
            cache_hit_rate_percent: Decimal::new(9_876, 2),
            ..Metrics::default()
        };

        let overview = overview_cards(&metrics);
        assert!(overview.contains("$123.46"));
        assert!(overview.contains("1,234,567"));
        assert!(overview.contains("9,876,543"));
        assert!(overview.contains("12.35%"));
        assert!(overview.contains("123,456 ms"));

        let cells = metrics_cells(&metrics);
        assert!(cells.contains(r#"data-value="123.456">$123.46"#));
        assert!(cells.contains(r#"data-value="9876543">9,876,543"#));
        assert!(cells.contains(r#"data-value="12.345">12.35%"#));
        assert!(cells.contains(r#"data-value="123456">123,456"#));
        assert!(cells.contains(r#"data-value="65432">65,432"#));
        assert!(cells.contains(r#"data-value="98.76">98.76%"#));
    }

    #[test]
    fn latency_status_uses_warning_and_breach_boundaries() {
        let compliant = latency_slo_card("P95 延遲", 59_999, 120_000, "ms");
        assert!(compliant.contains(r#"class="status">符合"#));

        let warning = latency_slo_card("P95 延遲", 60_000, 120_000, "ms");
        assert!(warning.contains(r#"class="status is-warning">警告"#));
        assert!(warning.contains("60,000 ms / 120,000 ms"));

        let breached = latency_slo_card("P95 延遲", 120_000, 120_000, "ms");
        assert!(breached.contains(r#"class="status is-breach">超標"#));
    }

    #[test]
    fn masks_request_ids_and_labels_the_default_user() {
        assert_eq!(mask_request_id("req-1234567890"), "req-1234••••••");
        assert_eq!(mask_request_id("req-e2e"), "req••••");
        assert_eq!(
            user_cell(DEFAULT_USER_ID, Some(DEFAULT_USER_ID)),
            r#"<td data-value="default_user_id" title="default_user_id">預設</td>"#
        );
    }

    #[test]
    fn generated_time_only_appears_in_footer() {
        let html = render_html(
            &report("model-a"),
            &SloConfig::built_in().expect("valid SLO"),
        )
        .expect("valid HTML");
        let footer = html.find(r#"<footer class="footer">"#).expect("footer");
        let generated_time = html
            .find("產生時間 2026-07-23T17:00:00+00:00")
            .expect("time");
        assert!(generated_time > footer);
        assert!(!html[..footer].contains("產生時間"));
        assert!(!html.contains("本檔案不含 API Key、Prompt、Response 或完整 Metadata"));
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
