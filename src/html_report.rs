//! 自包含 HTML 報表。

use std::str::FromStr;

use chrono_tz::Tz;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::report::{Metrics, Report};

const REPORT_CSS: &str = include_str!("../assets/report.css");
const REPORT_JS: &str = include_str!("../assets/report.js");
const DEFAULT_SLO: &str = include_str!("../assets/default-slo.json");
const REPORT_AMBIENT_B64: &str = include_str!("../assets/brand/report-ambient-v1.webp.b64");
const BRAND_LOGO_B64: &str = include_str!("../assets/brand/daily-pulse-logo-v2.png.b64");
const FAVICON_B64: &str = include_str!("../assets/brand/favicon-v2.png.b64");
const DEFAULT_USER_ID: &str = "default_user_id";
const LATENCY_WARNING_MS: u64 = 60_000;
const TOKEN_WARNING_THRESHOLD: u64 = 100_000_000;
const TOKEN_DANGER_THRESHOLD: u64 = 200_000_000;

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
#[allow(clippy::too_many_lines)]
pub fn render_html(report: &Report, slo: &SloConfig) -> Result<String, HtmlReportError> {
    let data = serde_json::to_string(&serde_json::json!({
        "report": report,
        "slo": slo
    }))
    .map_err(HtmlReportError::Json)?;
    let overview = &report.overview;
    let range_label = range_label(report);
    let title = format!("LiteLLM 每日脈動 · {range_label}");
    let (start_input, end_input) = time_input_values(report);
    let asset_css = format!(
        r#":root{{--report-ambient-image:url("data:image/webp;base64,{}");--brand-logo-image:url("data:image/png;base64,{}");}}"#,
        REPORT_AMBIENT_B64.trim(),
        BRAND_LOGO_B64.trim()
    );
    let favicon = format!("data:image/png;base64,{}", FAVICON_B64.trim());

    Ok(format!(
        r##"<!doctype html>
<html lang="zh-Hant-TW">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light">
<meta name="description" content="LiteLLM 成本、Token、效能與可靠度的營運觀測報表，可切換時間區間查看紀錄">
<title>{title}</title>
<link rel="icon" type="image/png" href="{favicon}">
<style>{asset_css}{css}</style>
</head>
<body>
<a class="skip-link" href="#report-content">跳到報表內容</a>
<main class="shell" id="report-content">
  <header class="masthead">
    <nav class="topbar" aria-label="報表識別">
      <a class="brand" href="#report-content" aria-label="LiteLLM 每日脈動首頁">
        <span class="brand-mark" aria-hidden="true"></span>
        <span>
          <strong class="brand-name">LiteLLM 每日脈動</strong>
          <span class="brand-edition">每日營運觀測</span>
        </span>
      </a>
      <span class="report-stamp">
        <span>目前顯示區間</span>
        <strong data-range-label>{range_label}</strong>
      </span>
    </nav>
    <div class="hero-layout">
      <div class="hero-copy">
        <p class="eyebrow">LiteLLM 運行洞察 · {timezone}</p>
        <h1>LiteLLM 每日脈動</h1>
        <p class="subtitle">切換時間區間，掌握不同時間的成本、Token、效能與逐筆紀錄，讓每一個異常訊號都有清楚脈絡。</p>
      </div>
      <dl class="meta">
        <div>
          <dt>統計時區</dt>
          <dd>{timezone}</dd>
        </div>
        <div>
          <dt>UTC 統計區間</dt>
          <dd><span data-range-start-utc>{start_utc}</span><span data-range-end-utc>{end_utc}</span></dd>
        </div>
      </dl>
    </div>
  </header>

  <section class="time-switch" aria-labelledby="time-switch-title">
    <div class="time-switch-heading">
      <div>
        <p class="section-kicker">時間切換</p>
        <h2 id="time-switch-title">查看不同時間的紀錄</h2>
      </div>
      <p class="time-switch-summary" data-time-summary aria-live="polite">目前顯示今天</p>
    </div>
    <div class="time-presets" role="group" aria-label="快速時間區間">
      <button class="time-preset is-active" type="button" data-time-preset="today">今天</button>
      <button class="time-preset" type="button" data-time-preset="all">全部區間</button>
      <button class="time-preset" type="button" data-time-preset="24h">最近 24 小時</button>
      <button class="time-preset" type="button" data-time-preset="7d">最近 7 天</button>
      <button class="time-preset" type="button" data-time-preset="30d">最近 30 天</button>
      <span class="time-shift">
        <button class="time-preset" type="button" data-time-shift="-1">← 前一天</button>
        <button class="time-preset" type="button" data-time-shift="1">後一天 →</button>
      </span>
    </div>
    <div class="time-inputs">
      <label class="time-field">
        <span>開始時間（{timezone}）</span>
        <input type="datetime-local" step="60" value="{start_input}" min="{start_input}" max="{end_input}" data-time-start>
      </label>
      <span class="time-arrow" aria-hidden="true">→</span>
      <label class="time-field">
        <span>結束時間（含該分鐘）</span>
        <input type="datetime-local" step="60" value="{end_input}" min="{start_input}" max="{end_input}" data-time-end>
      </label>
      <p class="time-error" data-time-error role="alert" hidden></p>
    </div>
    <p class="time-note">網頁只包含產生報表時抓取的區間資料，不會連回 LiteLLM；要查看更早或更晚的紀錄，請以 --from / --to 重新產生較長區間。</p>
  </section>

  <div class="signal-grid">
    <section class="overview-section" aria-labelledby="overview-title">
      <header class="section-heading">
        <div>
          <p class="section-kicker">區間摘要</p>
          <h2 id="overview-title">核心脈動</h2>
        </div>
        <p class="section-copy">關鍵用量與效能指標</p>
      </header>
      <div class="overview-grid" aria-label="總覽指標" data-overview-grid>
        {overview_cards}
      </div>
    </section>

    <section class="slo-section" aria-labelledby="slo-title">
      <header class="section-heading">
        <div>
          <p class="section-kicker">SLO 狀態</p>
          <h2 id="slo-title">服務健康度</h2>
        </div>
        <span class="live-indicator"><span aria-hidden="true"></span>目前區間狀態</span>
      </header>
      <div class="slo-grid" aria-label="SLO 狀態" data-slo-grid>
        {slo_cards}
      </div>
    </section>
  </div>

  <section class="explorer" aria-labelledby="explorer-title">
    <header class="explorer-heading">
      <div>
        <p class="section-kicker">明細導覽</p>
        <h2 id="explorer-title">排名與請求明細</h2>
      </div>
      <p class="section-copy">切換觀測維度、搜尋目前資料表，並點選欄位標題排序。</p>
    </header>

    <div class="toolbar">
      <div class="tabs" role="tablist" aria-label="報表資料表">
        <button class="tab" id="tab-keys" role="tab" aria-controls="panel-keys" aria-selected="true" data-filter-placeholder="輸入 Alias、使用者或團隊"><span class="tab-index">01</span><span>Virtual Key</span></button>
        <button class="tab" id="tab-users" role="tab" aria-controls="panel-users" aria-selected="false" data-filter-placeholder="輸入使用者或 User ID" tabindex="-1"><span class="tab-index">02</span><span>使用者</span></button>
        <button class="tab" id="tab-models" role="tab" aria-controls="panel-models" aria-selected="false" data-filter-placeholder="輸入模型或 Provider" tabindex="-1"><span class="tab-index">03</span><span>模型</span></button>
        <button class="tab" id="tab-slow" role="tab" aria-controls="panel-slow" aria-selected="false" data-filter-placeholder="輸入 Request ID、Alias、使用者或模型" tabindex="-1"><span class="tab-index">04</span><span>最慢請求</span></button>
        <button class="tab" id="tab-records" role="tab" aria-controls="panel-records" aria-selected="false" data-filter-placeholder="輸入 Request ID、Alias、使用者、模型或狀態" tabindex="-1"><span class="tab-index">05</span><span>逐筆紀錄</span></button>
      </div>
      <label class="filter-control">
        <span class="metric-label">篩選目前資料表</span>
        <span class="filter-wrap">
          <svg class="filter-icon" aria-hidden="true" viewBox="0 0 20 20"><circle cx="8.5" cy="8.5" r="5.5"></circle><path d="m13 13 4 4"></path></svg>
          <input class="filter" type="search" placeholder="輸入 Alias、使用者或團隊" data-table-filter>
        </span>
        <span class="filter-status" data-filter-status aria-live="polite"></span>
      </label>
    </div>

    <div class="pagination" aria-label="資料表分頁">
      <label class="page-size">
        <span>每頁筆數</span>
        <select data-page-size>
          <option value="10">10</option>
          <option value="20" selected>20</option>
          <option value="50">50</option>
          <option value="100">100</option>
          <option value="all">全部</option>
        </select>
      </label>
      <span class="pagination-info" data-pagination-info aria-live="polite"></span>
      <span class="pagination-actions">
        <button class="page-button" type="button" data-page-prev>上一頁</button>
        <label class="page-jump">
          <span class="visually-hidden">跳到頁碼</span>
          <input type="number" min="1" value="1" data-page-jump>
        </label>
        <button class="page-button" type="button" data-page-go>跳轉</button>
        <button class="page-button" type="button" data-page-next>下一頁</button>
      </span>
    </div>

    {key_panel}
    {user_panel}
    {model_panel}
    {slow_panel}
    {records_panel}
  </section>

  <footer class="footer">
    <span class="footer-brand"><span class="footer-mark" aria-hidden="true"></span><span><a href="https://github.com/es94111/litellm-reporter">litellm-reporter</a> {version}</span></span>
    <span>產生時間 {generated_at}</span>
  </footer>
</main>
<script id="report-data" type="application/json">{data}</script>
<script>{js}</script>
</body>
</html>
"##,
        title = escape_html(&title),
        favicon = favicon,
        asset_css = asset_css,
        css = REPORT_CSS,
        range_label = escape_html(&range_label),
        start_input = start_input,
        end_input = end_input,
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
        records_panel = records_panel(report),
        version = env!("CARGO_PKG_VERSION"),
        data = escape_json_for_script(&data),
        js = REPORT_JS
    ))
}

fn range_label(report: &Report) -> String {
    if report.info.start_day == report.info.end_day {
        report.info.start_day.to_string()
    } else {
        format!("{} – {}", report.info.start_day, report.info.end_day)
    }
}

/// 區間邊界轉成報表時區的 `datetime-local` 值；結束值是最後一個
/// 包含在內的分鐘（區間本身為左閉右開）。
fn time_input_values(report: &Report) -> (String, String) {
    let timezone = Tz::from_str(&report.info.timezone).unwrap_or(chrono_tz::UTC);
    let start = report
        .info
        .start_utc
        .with_timezone(&timezone)
        .format("%Y-%m-%dT%H:%M")
        .to_string();
    let end_inclusive = report.info.end_utc - chrono::Duration::minutes(1);
    let end = end_inclusive
        .with_timezone(&timezone)
        .format("%Y-%m-%dT%H:%M")
        .to_string();
    (start, end)
}

fn overview_cards(metrics: &Metrics) -> String {
    [
        card("總成本", &format!("${}", format_decimal(metrics.cost))),
        card("請求數", &format_u64(metrics.requests)),
        token_card("總 Token", metrics.total_tokens),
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

fn token_card(label: &str, value: u64) -> String {
    format!(
        r#"<article class="metric metric-tokens"><span class="metric-label">{}</span><strong class="metric-value">{}</strong></article>"#,
        escape_html(label),
        format_token_value(value)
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
        "點 Alias 展開此金鑰最近 5 筆請求（時間、模型、使用者、狀態、Token、費用、延遲）。",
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
        "優先以 Email 顯示，沒有 Email 時使用 User ID。點使用者展開各模型統計（請求數、Token、費用、失敗/總請求、失敗率）。",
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
                r#"<tr data-search="{search}"><td data-value="{rank}">{rank}</td><td class="request-id-cell" data-value="{request_id}" data-copy-request-id="{request_id}" title="雙擊複製完整 Request ID">{short_request_id}</td><td>{start}</td><td>{alias}</td>{user}<td>{model}</td><td>{status}</td><td data-value="{cost}">${formatted_cost}</td><td data-value="{latency}">{formatted_latency}</td><td data-value="{ttft}">{formatted_ttft}</td></tr>"#,
                search = escape_html(&search.to_lowercase()),
                rank = row.rank,
                request_id = escape_html(&row.request_id),
                short_request_id = escape_html(&shorten_request_id(&row.request_id)),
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

#[allow(clippy::format_collect)]
fn records_panel(report: &Report) -> String {
    // 無 JavaScript 時先顯示最新 20 筆；啟用後由 report.js 依目前
    // 時間區間、篩選、排序與分頁重新渲染全部紀錄。
    let timezone = Tz::from_str(&report.info.timezone).unwrap_or(chrono_tz::UTC);
    let rows = report
        .records
        .iter()
        .rev()
        .take(20)
        .map(|row| {
            let search = format!(
                "{} {} {} {} {}",
                row.request_id,
                row.key_alias,
                row.user_email.as_deref().or(row.user_id.as_deref()).unwrap_or_default(),
                row.model,
                row.status
            );
            let start = row
                .start_time
                .with_timezone(&timezone)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string();
            format!(
                r#"<tr data-search="{search}"><td>{start}</td><td class="request-id-cell" data-value="{request_id}" data-copy-request-id="{request_id}" title="雙擊複製完整 Request ID">{short_request_id}</td><td>{alias}</td>{user}<td>{model}</td><td>{status}</td><td data-value="{cost}">${formatted_cost}</td><td data-value="{tokens}">{formatted_tokens}</td><td data-value="{latency}">{formatted_latency}</td><td data-value="{ttft}">{formatted_ttft}</td></tr>"#,
                search = escape_html(&search.to_lowercase()),
                start = start,
                request_id = escape_html(&row.request_id),
                short_request_id = escape_html(&shorten_request_id(&row.request_id)),
                alias = escape_html(&row.key_alias),
                user = user_cell(
                    row.user_email
                        .as_deref()
                        .or(row.user_id.as_deref())
                        .unwrap_or("未識別使用者"),
                    None
                ),
                model = escape_html(&row.model),
                status = escape_html(&row.status),
                cost = row.cost,
                formatted_cost = format_decimal(row.cost),
                tokens = row.total_tokens,
                formatted_tokens = format_token_value(row.total_tokens),
                latency = row.latency_ms,
                formatted_latency = format_u64(row.latency_ms),
                ttft = row.ttft_ms.unwrap_or_default(),
                formatted_ttft = row.ttft_ms.map(format_u64).unwrap_or_default()
            )
        })
        .collect::<String>();
    panel_custom(
        "panel-records",
        "tab-records",
        "逐筆紀錄",
        "目前時間區間內的全部請求，預設依開始時間由新到舊排列。",
        &[
            "開始時間",
            "Request ID",
            "Alias",
            "使用者",
            "模型",
            "狀態",
            "成本",
            "Token",
            "延遲 ms",
            "TTFT ms",
        ],
        &rows,
        report.records.is_empty(),
        true,
    )
}

fn metrics_cells(metrics: &Metrics) -> String {
    format!(
        r#"<td data-value="{cost}">${formatted_cost}</td><td data-value="{requests}">{requests}</td><td data-value="{tokens}">{formatted_tokens}</td><td data-value="{failure}">{failed}/{requests} ({formatted_failure}%)</td><td data-value="{latency}">{formatted_latency}</td><td data-value="{ttft}">{formatted_ttft}</td><td data-value="{cache}">{formatted_cache}%</td><td data-value="{retries}">{retries}</td><td data-value="{peak}">{peak}</td>"#,
        cost = metrics.cost,
        formatted_cost = format_decimal(metrics.cost),
        requests = metrics.requests,
        tokens = metrics.total_tokens,
        formatted_tokens = format_token_value(metrics.total_tokens),
        failure = metrics.failure_rate_percent,
        failed = metrics.failed_requests,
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

fn format_token_value(value: u64) -> String {
    let formatted = format_u64(value);
    if value > TOKEN_DANGER_THRESHOLD {
        format!(
            r#"<span class="token-badge is-danger" title="超過 200M Tokens">{formatted}</span>"#
        )
    } else if value > TOKEN_WARNING_THRESHOLD {
        format!(
            r#"<span class="token-badge is-warning" title="超過 100M Tokens">{formatted}</span>"#
        )
    } else {
        formatted
    }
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

fn shorten_request_id(value: &str) -> String {
    const VISIBLE_CHARACTERS: usize = 8;

    if value.chars().count() <= VISIBLE_CHARACTERS {
        return value.to_owned();
    }
    let prefix = value.chars().take(VISIBLE_CHARACTERS).collect::<String>();
    format!("{prefix}…")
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
    let copy_html = if copy.is_empty() {
        String::new()
    } else {
        format!(r#"<p class="section-copy">{}</p>"#, escape_html(copy))
    };
    format!(
        r#"<section class="panel" id="{id}" role="tabpanel" aria-labelledby="{labelled_by}"{hidden_attribute}><div class="panel-heading"><h2>{title}</h2>{copy_html}</div><div class="table-frame"><table><thead><tr>{header}</tr></thead><tbody>{body}</tbody></table></div></section>"#,
        id = escape_html(id),
        labelled_by = escape_html(labelled_by),
        title = escape_html(title),
        copy_html = copy_html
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
                start_day: chrono::NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid day"),
                end_day: chrono::NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid day"),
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
            records: vec![],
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
        assert!(html.contains("<h1>LiteLLM 每日脈動</h1>"));
        assert!(html.contains(r#"rel="icon" type="image/png" href="data:image/png;base64,"#));
        assert!(html.contains("data:image/webp;base64,"));
        assert!(!html.contains("依成本排序，身分欄位由 active 與 deleted Key 補強。"));
        assert!(html.contains(r#"href="https://github.com/es94111/litellm-reporter""#));
        assert!(!html.contains("doggy8088"));
        // 時間切換、逐筆紀錄與分頁控制都必須存在於自包含網頁中。
        assert!(html.contains("data-time-start"));
        assert!(html.contains("data-time-end"));
        assert!(html.contains(r#"data-time-preset="7d""#));
        // 預設區間是今天，不是全部區間。
        assert!(html.contains(r#"data-time-preset="today">今天</button>"#));
        assert!(html.contains("最近 5 筆請求"));
        assert!(html.contains("各模型統計"));
        assert!(html.contains(r#"data-time-shift="-1""#));
        assert!(html.contains("查看不同時間的紀錄"));
        assert!(html.contains(r#"id="panel-records""#));
        assert!(html.contains("data-page-size"));
        assert!(html.contains(r#"value="2026-07-23T00:00""#));
        assert!(html.contains(r#"value="2026-07-23T23:59""#));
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
        assert!(cells.contains(r#"data-value="12.345">0/1234567 (12.35%)"#));
        assert!(cells.contains(r#"data-value="123456">123,456"#));
        assert!(cells.contains(r#"data-value="65432">65,432"#));
        assert!(cells.contains(r#"data-value="98.76">98.76%"#));
    }

    #[test]
    fn token_badges_use_strict_warning_and_danger_boundaries() {
        assert_eq!(format_token_value(100_000_000), "100,000,000");

        let warning = format_token_value(100_000_001);
        assert!(warning.contains(r#"class="token-badge is-warning""#));
        assert!(warning.contains("100,000,001"));

        let warning_boundary = format_token_value(200_000_000);
        assert!(warning_boundary.contains(r#"class="token-badge is-warning""#));
        assert!(!warning_boundary.contains("is-danger"));

        let danger = format_token_value(200_000_001);
        assert!(danger.contains(r#"class="token-badge is-danger""#));
        assert!(danger.contains("200,000,001"));

        let cells = metrics_cells(&Metrics {
            total_tokens: 200_000_001,
            ..Metrics::default()
        });
        assert!(cells.contains(r#"data-value="200000001"><span class="token-badge is-danger""#));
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
    fn shortens_request_ids_and_labels_the_default_user() {
        assert_eq!(shorten_request_id("req-1234567890"), "req-1234…");
        assert_eq!(shorten_request_id("req-e2e"), "req-e2e");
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
