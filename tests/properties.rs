use chrono::{TimeZone, Utc};
use litellm_reporter::api::SpendLog;
use litellm_reporter::csv_report::render_csv;
use litellm_reporter::html_report::escape_html;
use litellm_reporter::report::{ReportInfo, build_report};
use proptest::prelude::*;
use rust_decimal::Decimal;
use serde_json::json;

fn info() -> ReportInfo {
    ReportInfo {
        day: chrono::NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid day"),
        start_day: chrono::NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid day"),
        end_day: chrono::NaiveDate::from_ymd_opt(2026, 7, 23).expect("valid day"),
        timezone: "UTC".into(),
        start_utc: Utc
            .with_ymd_and_hms(2026, 7, 23, 0, 0, 0)
            .single()
            .expect("valid start"),
        end_utc: Utc
            .with_ymd_and_hms(2026, 7, 24, 0, 0, 0)
            .single()
            .expect("valid end"),
        generated_at: Utc
            .with_ymd_and_hms(2026, 7, 24, 1, 0, 0)
            .single()
            .expect("valid generated time"),
    }
}

fn record(index: usize, cost_micros: u32, tokens: u32, failed: bool) -> SpendLog {
    let seconds = i64::try_from(index).expect("test index fits i64");
    let start = info().start_utc + chrono::Duration::seconds(seconds);
    SpendLog::try_from(json!({
        "request_id": format!("req-{index:04}"),
        "api_key": format!("hash-{}", index % 4),
        "spend": Decimal::new(i64::from(cost_micros), 6).to_string(),
        "total_tokens": tokens,
        "prompt_tokens": tokens / 2,
        "completion_tokens": tokens - tokens / 2,
        "startTime": start.to_rfc3339(),
        "endTime": (start + chrono::Duration::milliseconds(100)).to_rfc3339(),
        "request_duration_ms": 100,
        "model": format!("model-{}", index % 3),
        "user": format!("user-{}", index % 5),
        "status": if failed { "failure" } else { "success" },
        "metadata": {
            "user_api_key_alias": format!("alias-{}", index % 4),
            "user_api_key_user_email": format!("user-{}@example.com", index % 5)
        }
    }))
    .expect("generated record is valid")
}

proptest! {
    #[test]
    fn aggregate_conserves_requests_cost_and_tokens(
        input in prop::collection::vec((0_u32..1_000_000, 0_u32..100_000, any::<bool>()), 0..80)
    ) {
        let records: Vec<_> = input
            .iter()
            .enumerate()
            .map(|(index, (cost, tokens, failed))| record(index, *cost, *tokens, *failed))
            .collect();
        let references: Vec<_> = records.iter().collect();
        let report = build_report(info(), &references);
        let expected_cost = input.iter().fold(Decimal::ZERO, |total, (cost, _, _)| {
            total + Decimal::new(i64::from(*cost), 6)
        });
        let expected_tokens = input
            .iter()
            .fold(0_u64, |total, (_, tokens, _)| total + u64::from(*tokens));

        prop_assert_eq!(report.overview.requests, input.len() as u64);
        prop_assert_eq!(report.overview.cost, expected_cost);
        prop_assert_eq!(report.overview.total_tokens, expected_tokens);
        prop_assert_eq!(
            report.models.iter().map(|row| row.metrics.requests).sum::<u64>(),
            report.overview.requests
        );
        prop_assert_eq!(
            report.models.iter().map(|row| row.metrics.cost).sum::<Decimal>(),
            report.overview.cost
        );
    }

    #[test]
    fn ranking_is_stable_when_input_order_is_reversed(
        input in prop::collection::vec((0_u32..100_000, 0_u32..10_000, any::<bool>()), 0..60)
    ) {
        let records: Vec<_> = input
            .iter()
            .enumerate()
            .map(|(index, (cost, tokens, failed))| record(index, *cost, *tokens, *failed))
            .collect();
        let forward: Vec<_> = records.iter().collect();
        let reverse: Vec<_> = records.iter().rev().collect();
        let first = build_report(info(), &forward);
        let second = build_report(info(), &reverse);
        prop_assert_eq!(first.overview, second.overview);
        prop_assert_eq!(first.models, second.models);
        prop_assert_eq!(first.users, second.users);
        prop_assert_eq!(first.virtual_keys, second.virtual_keys);
        prop_assert_eq!(first.slow_requests, second.slow_requests);
    }

    #[test]
    fn html_escape_never_leaves_raw_markup_delimiters(value in ".*") {
        let escaped = escape_html(&value);
        prop_assert!(!escaped.contains('<'));
        prop_assert!(!escaped.contains('>'));
        prop_assert!(!escaped.contains('"'));
        prop_assert!(!escaped.contains('\''));
    }

    #[test]
    fn csv_prefixes_formula_like_model_names(
        first in prop_oneof![Just('='), Just('+'), Just('-'), Just('@'), Just('\t'), Just('\r')],
        tail in "[A-Za-z0-9 ]{0,32}"
    ) {
        let model = format!("{first}{tail}");
        let mut generated = record(0, 1, 1, false);
        generated.model.clone_from(&model);
        let report = build_report(info(), &[&generated]);
        let csv = render_csv(&report).expect("CSV should render");
        let mut reader = csv::Reader::from_reader(csv.models.as_slice());
        let row = reader.records().next().expect("one row").expect("valid row");
        let expected = format!("'{model}");
        prop_assert_eq!(row.get(1), Some(expected.as_str()));
    }
}
