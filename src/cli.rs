//! 公開 CLI 介面與報表工作流程。

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result, bail};
use atomic_write_file::AtomicWriteFile;
use chrono::{DateTime, Days, LocalResult, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use clap::{Args, Parser, Subcommand, ValueEnum};
use thiserror::Error;

use crate::api::{ClientOptions, LiteLlmClient, UtcRange};
use crate::csv_report::render_csv;
use crate::html_report::{SloConfig, render_html};
use crate::report::{Exclusions, ReportInfo, build_report};

const DEFAULT_TIMEZONE: &str = "Asia/Taipei";
const DEFAULT_OUTPUT_DIR: &str = "./reports";
const DEFAULT_BASE_URL: &str = "http://127.0.0.1:4000/";
const BASE_URL_ENV: &str = "LITELLM_REPORTER_BASE_URL";
const API_KEY_ENV: &str = "LITELLM_REPORTER_API_KEY";

/// `litellm-reporter` 命令列。
#[derive(Clone, Debug, Parser)]
#[command(
    name = "litellm-reporter",
    version,
    about = "產生 LiteLLM Spend Log 的 CSV 與自包含 HTML 報表"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

/// 支援的子命令。
#[derive(Clone, Debug, Subcommand)]
pub enum Command {
    /// 產生指定本地日或日期區間的報表。
    Generate(GenerateArgs),
}

/// `generate` 參數。
#[derive(Clone, Debug, Args)]
pub struct GenerateArgs {
    /// YYYY-MM-DD、today 或 yesterday；與 --from/--to 不可同時使用。
    #[arg(long, conflicts_with_all = ["from", "to"])]
    pub day: Option<String>,

    /// 區間起始本地日（含），YYYY-MM-DD、today 或 yesterday；須與 --to 同時使用。
    #[arg(long, requires = "to")]
    pub from: Option<String>,

    /// 區間結束本地日（含），YYYY-MM-DD、today 或 yesterday；須與 --from 同時使用。
    #[arg(long, requires = "from")]
    pub to: Option<String>,

    /// IANA 時區名稱。
    #[arg(long, default_value = DEFAULT_TIMEZONE)]
    pub timezone: String,

    /// 報表輸出目錄。
    #[arg(long, default_value = DEFAULT_OUTPUT_DIR)]
    pub output_dir: PathBuf,

    /// 輸出格式。
    #[arg(long, value_enum, default_value_t = OutputFormat::All)]
    pub format: OutputFormat,

    /// `LiteLLM` Proxy Base URL。
    #[arg(
        long,
        env = BASE_URL_ENV,
        help = "LiteLLM Proxy Base URL；未設定或空白時使用 http://127.0.0.1:4000/。"
    )]
    pub base_url: Option<String>,

    /// 從標準輸入讀取 API Key。
    #[arg(long)]
    pub api_key_stdin: bool,

    /// 身分補強失敗時的處理方式。
    #[arg(long, value_enum, default_value_t = IdentityEnrichment::BestEffort)]
    pub identity_enrichment: IdentityEnrichment,

    /// 排除指定 User ID，可重複。
    #[arg(long)]
    pub exclude_user_id: Vec<String>,

    /// 排除指定 Key Alias，可重複。
    #[arg(long)]
    pub exclude_key_alias: Vec<String>,

    /// 自訂 SLO JSON。
    #[arg(long)]
    pub slo_config: Option<PathBuf>,
}

/// 輸出格式。
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum OutputFormat {
    All,
    Csv,
    Html,
}

impl OutputFormat {
    fn includes_csv(self) -> bool {
        matches!(self, Self::All | Self::Csv)
    }

    fn includes_html(self) -> bool {
        matches!(self, Self::All | Self::Html)
    }
}

/// 身分補強策略。
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum IdentityEnrichment {
    BestEffort,
    Required,
    Off,
}

/// 成功執行摘要。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationSummary {
    pub output_dir: PathBuf,
    pub records: usize,
    pub files: usize,
}

/// 已解析的本地報表區間與 UTC 邊界。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedDay {
    /// 區間最後一天；保留此欄位相容既有單日消費者。
    pub day: NaiveDate,
    pub start_day: NaiveDate,
    pub end_day: NaiveDate,
    pub timezone: Tz,
    pub range: UtcRange,
}

/// 單次報表允許的最長區間（天，含首尾）。
pub const MAX_RANGE_DAYS: i64 = 366;

/// 日期與時區解析錯誤。
#[derive(Debug, Error)]
pub enum DateError {
    #[error("無效日期，必須是 YYYY-MM-DD、today 或 yesterday")]
    InvalidDay,
    #[error("無效 IANA 時區：{0}")]
    InvalidTimezone(String),
    #[error("日期超出支援範圍")]
    OutOfRange,
    #[error("指定時區不存在這個本地日期：{0}")]
    NonexistentLocalDay(NaiveDate),
    #[error("--from 不可晚於 --to")]
    InvalidRangeOrder,
    #[error("報表區間不可超過 {MAX_RANGE_DAYS} 天")]
    RangeTooLong,
    #[error(transparent)]
    InvalidRange(#[from] crate::api::ApiError),
}

/// 執行 CLI。
///
/// # Errors
///
/// 參數、憑證、API、報表編碼或檔案寫入失敗時回傳錯誤。
pub async fn run(cli: Cli) -> Result<GenerationSummary> {
    match cli.command {
        Command::Generate(arguments) => generate(arguments).await,
    }
}

async fn generate(arguments: GenerateArgs) -> Result<GenerationSummary> {
    let resolved = resolve_range(
        arguments.day.as_deref(),
        arguments.from.as_deref(),
        arguments.to.as_deref(),
        &arguments.timezone,
        Utc::now(),
    )?;
    let base_url = resolve_base_url(arguments.base_url.as_deref());
    let api_key = read_api_key(arguments.api_key_stdin)?;
    let client = LiteLlmClient::new(base_url, api_key, ClientOptions::default())?;
    let mut records = client.fetch_spend_logs(resolved.range).await?;

    match arguments.identity_enrichment {
        IdentityEnrichment::BestEffort => match client.fetch_identity_index(&[]).await {
            Ok(index) => index.enrich(&mut records),
            Err(error) => eprintln!("警告：身分補強失敗，改用 Spend Log 既有欄位：{error}"),
        },
        IdentityEnrichment::Required => {
            client.fetch_identity_index(&[]).await?.enrich(&mut records);
        }
        IdentityEnrichment::Off => {}
    }

    let exclusions = Exclusions {
        user_ids: arguments.exclude_user_id,
        key_aliases: arguments.exclude_key_alias,
    };
    let retained = exclusions.retain(&records);
    let report = build_report(
        ReportInfo {
            day: resolved.day,
            start_day: resolved.start_day,
            end_day: resolved.end_day,
            timezone: arguments.timezone,
            start_utc: resolved.range.start,
            end_utc: resolved.range.end,
            generated_at: Utc::now(),
        },
        &retained,
    );
    let slo = load_slo(arguments.slo_config.as_deref())?;

    ensure_secure_directory(&arguments.output_dir)?;
    let mut file_count = 0;
    if arguments.format.includes_csv() {
        let bundle = render_csv(&report)?;
        for (name, content) in bundle.files() {
            atomic_write(&arguments.output_dir.join(name), content)?;
            file_count += 1;
        }
    }
    if arguments.format.includes_html() {
        let html = render_html(&report, &slo)?;
        atomic_write(&arguments.output_dir.join("report.html"), html.as_bytes())?;
        file_count += 1;
    }

    Ok(GenerationSummary {
        output_dir: arguments.output_dir,
        records: retained.len(),
        files: file_count,
    })
}

fn resolve_base_url(value: Option<&str>) -> &str {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_BASE_URL)
}

fn load_slo(path: Option<&Path>) -> Result<SloConfig> {
    match path {
        Some(path) => {
            let source = fs::read_to_string(path)
                .with_context(|| format!("無法讀取 SLO 設定：{}", path.display()))?;
            SloConfig::from_json(&source).context("無法解析自訂 SLO 設定")
        }
        None => SloConfig::built_in().context("無法解析內建 SLO 設定"),
    }
}

fn read_api_key(from_stdin: bool) -> Result<String> {
    let environment_key = env::var(API_KEY_ENV).ok();
    if from_stdin && environment_key.is_some() {
        bail!("--api-key-stdin 與 LITELLM_REPORTER_API_KEY 不可同時使用");
    }

    let key = if from_stdin {
        let mut input = String::new();
        io::stdin()
            .read_to_string(&mut input)
            .context("無法從標準輸入讀取 API Key")?;
        input
    } else {
        environment_key.context("缺少 LITELLM_REPORTER_API_KEY；也可使用 --api-key-stdin")?
    };
    let key = key.trim().to_owned();
    if key.is_empty() {
        bail!("API Key 不可為空");
    }
    Ok(key)
}

/// 解析單一報表日，並計算該時區的 UTC 左閉右開區間。
///
/// # Errors
///
/// 日期、時區或本地日期邊界無效時回傳錯誤。
pub fn resolve_day(
    day: &str,
    timezone: &str,
    now_utc: DateTime<Utc>,
) -> Result<ResolvedDay, DateError> {
    resolve_range(Some(day), None, None, timezone, now_utc)
}

/// 解析報表區間：`--day` 單日，或 `--from`/`--to` 含首尾的本地日期區間。
///
/// 未指定任何日期時使用指定時區的今天。區間轉成 UTC 左閉右開邊界：
/// 起始日 00:00（含）到結束日次日 00:00（不含），夏令時間切換日因此
/// 可能是 23 或 25 小時。
///
/// # Errors
///
/// 日期、時區、區間順序、區間長度或本地日期邊界無效時回傳錯誤。
pub fn resolve_range(
    day: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
    timezone: &str,
    now_utc: DateTime<Utc>,
) -> Result<ResolvedDay, DateError> {
    let timezone =
        Tz::from_str(timezone).map_err(|_| DateError::InvalidTimezone(timezone.into()))?;
    let today = now_utc.with_timezone(&timezone).date_naive();
    let (start_day, end_day) = if let (Some(from), Some(to)) = (from, to) {
        (parse_day(from, today)?, parse_day(to, today)?)
    } else {
        let day = parse_day(day.unwrap_or("today"), today)?;
        (day, day)
    };
    if start_day > end_day {
        return Err(DateError::InvalidRangeOrder);
    }
    if (end_day - start_day).num_days() + 1 > MAX_RANGE_DAYS {
        return Err(DateError::RangeTooLong);
    }
    let day_after_end = end_day
        .checked_add_days(Days::new(1))
        .ok_or(DateError::OutOfRange)?;
    let start = local_day_boundary(timezone, start_day)?;
    let end = local_day_boundary(timezone, day_after_end)?;

    Ok(ResolvedDay {
        day: end_day,
        start_day,
        end_day,
        timezone,
        range: UtcRange::new(start.with_timezone(&Utc), end.with_timezone(&Utc))?,
    })
}

fn parse_day(value: &str, today: NaiveDate) -> Result<NaiveDate, DateError> {
    match value {
        "today" => Ok(today),
        "yesterday" => today
            .checked_sub_days(Days::new(1))
            .ok_or(DateError::OutOfRange),
        value => NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| DateError::InvalidDay),
    }
}

fn local_day_boundary(timezone: Tz, day: NaiveDate) -> Result<DateTime<Tz>, DateError> {
    let midnight = day.and_hms_opt(0, 0, 0).ok_or(DateError::OutOfRange)?;
    for offset in 0_i64..86_400 {
        let candidate = midnight
            .checked_add_signed(chrono::Duration::seconds(offset))
            .ok_or(DateError::OutOfRange)?;
        if candidate.date() != day {
            break;
        }
        match timezone.from_local_datetime(&candidate) {
            LocalResult::Single(value) => return Ok(value),
            LocalResult::Ambiguous(first, second) => {
                return Ok(if first <= second { first } else { second });
            }
            LocalResult::None => {}
        }
    }
    Err(DateError::NonexistentLocalDay(day))
}

fn ensure_secure_directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path).with_context(|| format!("無法建立輸出目錄：{}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .with_context(|| format!("無法設定輸出目錄權限：{}", path.display()))?;
    }
    Ok(())
}

fn atomic_write(path: &Path, content: &[u8]) -> Result<()> {
    let mut file = AtomicWriteFile::open(path)
        .with_context(|| format!("無法建立原子輸出檔：{}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        file.set_permissions(fs::Permissions::from_mode(0o600))
            .with_context(|| format!("無法設定輸出檔權限：{}", path.display()))?;
    }
    file.write_all(content)
        .with_context(|| format!("無法寫入報表：{}", path.display()))?;
    file.sync_all()
        .with_context(|| format!("無法同步報表：{}", path.display()))?;
    file.commit()
        .with_context(|| format!("無法提交原子輸出檔：{}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use clap::Parser;

    use super::*;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 7, 23, 4, 0, 0)
            .single()
            .expect("valid now")
    }

    #[test]
    fn parses_today_yesterday_and_explicit_day_in_timezone() {
        let today = resolve_day("today", "Asia/Taipei", now()).expect("today");
        let yesterday = resolve_day("yesterday", "Asia/Taipei", now()).expect("yesterday");
        let explicit = resolve_day("2026-07-23", "Asia/Taipei", now()).expect("explicit");

        assert_eq!(
            today.day,
            NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid day")
        );
        assert_eq!(
            yesterday.day,
            NaiveDate::from_ymd_opt(2026, 7, 22).expect("valid day")
        );
        assert_eq!(today, explicit);
        assert_eq!(
            explicit.range.start,
            Utc.with_ymd_and_hms(2026, 7, 22, 16, 0, 0)
                .single()
                .expect("valid boundary")
        );
    }

    #[test]
    fn handles_23_and_25_hour_dst_days() {
        let spring = resolve_day("2026-03-08", "America/New_York", now()).expect("spring day");
        let autumn = resolve_day("2026-11-01", "America/New_York", now()).expect("autumn day");
        assert_eq!(
            spring.range.end - spring.range.start,
            chrono::Duration::hours(23)
        );
        assert_eq!(
            autumn.range.end - autumn.range.start,
            chrono::Duration::hours(25)
        );
    }

    #[test]
    fn parses_inclusive_date_range_in_timezone() {
        let resolved = resolve_range(
            None,
            Some("2026-07-01"),
            Some("2026-07-23"),
            "Asia/Taipei",
            now(),
        )
        .expect("valid range");
        assert_eq!(
            resolved.start_day,
            NaiveDate::from_ymd_opt(2026, 7, 1).expect("valid start day")
        );
        assert_eq!(
            resolved.end_day,
            NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid end day")
        );
        assert_eq!(resolved.day, resolved.end_day);
        assert_eq!(
            resolved.range.start,
            Utc.with_ymd_and_hms(2026, 6, 30, 16, 0, 0)
                .single()
                .expect("valid start boundary")
        );
        assert_eq!(
            resolved.range.end,
            Utc.with_ymd_and_hms(2026, 7, 23, 16, 0, 0)
                .single()
                .expect("valid end boundary")
        );
    }

    #[test]
    fn rejects_reversed_or_overlong_range() {
        assert!(matches!(
            resolve_range(None, Some("2026-07-23"), Some("2026-07-01"), "UTC", now()),
            Err(DateError::InvalidRangeOrder)
        ));
        assert!(matches!(
            resolve_range(None, Some("2025-01-01"), Some("2026-12-31"), "UTC", now()),
            Err(DateError::RangeTooLong)
        ));
    }

    #[test]
    fn cli_requires_both_range_bounds_and_rejects_day_conflict() {
        assert!(
            Cli::try_parse_from(["litellm-reporter", "generate", "--from", "2026-07-01"]).is_err()
        );
        assert!(
            Cli::try_parse_from([
                "litellm-reporter",
                "generate",
                "--day",
                "2026-07-23",
                "--from",
                "2026-07-01",
                "--to",
                "2026-07-23",
            ])
            .is_err()
        );
        let cli = Cli::try_parse_from([
            "litellm-reporter",
            "generate",
            "--from",
            "2026-07-01",
            "--to",
            "2026-07-23",
        ])
        .expect("valid range arguments");
        match cli.command {
            Command::Generate(arguments) => {
                assert_eq!(arguments.from.as_deref(), Some("2026-07-01"));
                assert_eq!(arguments.to.as_deref(), Some("2026-07-23"));
                assert_eq!(arguments.day, None);
            }
        }
    }

    #[test]
    fn rejects_invalid_day_and_timezone() {
        assert!(matches!(
            resolve_day("2026-02-30", "Asia/Taipei", now()),
            Err(DateError::InvalidDay)
        ));
        assert!(matches!(
            resolve_day("today", "Mars/Olympus", now()),
            Err(DateError::InvalidTimezone(_))
        ));
    }

    #[test]
    fn cli_does_not_accept_plaintext_api_key_argument() {
        let error =
            Cli::try_parse_from(["litellm-reporter", "generate", "--api-key", "sk-synthetic"])
                .expect_err("plaintext key argument must be rejected");
        assert!(
            error
                .to_string()
                .contains("unexpected argument '--api-key'")
        );
    }

    #[test]
    fn defaults_output_directory_to_reports() {
        let cli =
            Cli::try_parse_from(["litellm-reporter", "generate"]).expect("valid CLI arguments");
        match cli.command {
            Command::Generate(arguments) => {
                assert_eq!(arguments.output_dir, PathBuf::from("./reports"));
            }
        }
    }

    #[test]
    fn defaults_base_url_when_missing_or_blank() {
        assert_eq!(resolve_base_url(None), DEFAULT_BASE_URL);
        assert_eq!(resolve_base_url(Some("")), DEFAULT_BASE_URL);
        assert_eq!(resolve_base_url(Some(" \t\n ")), DEFAULT_BASE_URL);
    }

    #[test]
    fn trims_explicit_base_url() {
        assert_eq!(
            resolve_base_url(Some(" https://litellm.example.com/ ")),
            "https://litellm.example.com/"
        );
    }

    #[test]
    fn atomic_output_replaces_existing_file_and_sets_unix_permissions() {
        let directory = tempfile::tempdir().expect("temporary directory");
        ensure_secure_directory(directory.path()).expect("secure directory");
        let path = directory.path().join("report.html");
        atomic_write(&path, b"first").expect("first write");
        atomic_write(&path, b"second").expect("replacement write");
        assert_eq!(fs::read(&path).expect("read output"), b"second");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            assert_eq!(
                fs::metadata(directory.path())
                    .expect("directory metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(&path)
                    .expect("file metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn parses_custom_slo_json() {
        let source = r#"{
            "p95_latency_ms": 100,
            "p95_ttft_ms": 50,
            "failure_rate_percent": "1.5",
            "p95_litellm_overhead_ms": 10
        }"#;
        let slo = SloConfig::from_json(source).expect("valid SLO");
        assert_eq!(slo.failure_rate_percent, rust_decimal::Decimal::new(15, 1));
    }
}
