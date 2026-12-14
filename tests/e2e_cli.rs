use std::fs;
use std::process::Command;

use assert_cmd::cargo::cargo_bin;
use serde_json::json;
use tempfile::tempdir;
use wiremock::matchers::{method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SYNTHETIC_KEY: &str = "sk-synthetic-e2e-never-real";
const SENSITIVE_PROMPT: &str = "SENSITIVE_PROMPT_MUST_NOT_APPEAR";
const SENSITIVE_RESPONSE: &str = "SENSITIVE_RESPONSE_MUST_NOT_APPEAR";

async fn mount_success_mocks(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/spend/logs/v2"))
        .and(query_param("page", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{
                "request_id": "req-e2e",
                "api_key": "hashed-e2e",
                "spend": "0.125",
                "total_tokens": 120,
                "prompt_tokens": 80,
                "completion_tokens": 40,
                "startTime": "2026-07-23T01:00:00Z",
                "endTime": "2026-07-23T01:00:01Z",
                "completionStartTime": "2026-07-23T01:00:00.250Z",
                "request_duration_ms": 1000,
                "model": "<script>model</script>",
                "status": "success",
                "metadata": {
                    "user_api_key_alias": "=unsafe-alias",
                    "user_api_key_user_email": "student@example.com"
                },
                "messages": [{"content": SENSITIVE_PROMPT}],
                "response": {"content": SENSITIVE_RESPONSE},
                "authorization": SYNTHETIC_KEY
            }],
            "total": 1,
            "page": 1,
            "page_size": 100,
            "total_pages": 1
        })))
        .expect(2)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/key/list"))
        .and(query_param_is_missing("status"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "keys": [{
                "token": "hashed-e2e",
                "key_alias": "key-list-alias",
                "user_id": "user-e2e",
                "team_id": "team-e2e"
            }],
            "total_count": 1,
            "current_page": 1,
            "total_pages": 1
        })))
        .expect(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/key/list"))
        .and(query_param("status", "deleted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "keys": [],
            "total_count": 0,
            "current_page": 1,
            "total_pages": 0
        })))
        .expect(1)
        .mount(server)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn generates_six_safe_report_files_end_to_end() {
    let server = MockServer::start().await;
    mount_success_mocks(&server).await;

    let directory = tempdir().expect("temporary output directory");
    let output = Command::new(cargo_bin!("litellm-reporter"))
        .args([
            "generate",
            "--day",
            "2026-07-23",
            "--timezone",
            "UTC",
            "--output-dir",
        ])
        .arg(directory.path())
        .env("LITELLM_REPORTER_BASE_URL", server.uri())
        .env("LITELLM_REPORTER_API_KEY", SYNTHETIC_KEY)
        .output()
        .expect("binary should run");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains(SYNTHETIC_KEY));
    assert!(!String::from_utf8_lossy(&output.stderr).contains(SYNTHETIC_KEY));

    let expected = [
        "overview.csv",
        "virtual_keys.csv",
        "users.csv",
        "models.csv",
        "slow_requests.csv",
        "report.html",
    ];
    for name in expected {
        let path = directory.path().join(name);
        assert!(path.is_file(), "missing {name}");
        let content = fs::read_to_string(path).expect("UTF-8 report");
        assert!(!content.contains(SYNTHETIC_KEY));
        assert!(!content.contains(SENSITIVE_PROMPT));
        assert!(!content.contains(SENSITIVE_RESPONSE));
    }

    let html = fs::read_to_string(directory.path().join("report.html")).expect("HTML report");
    assert!(html.contains("&lt;script&gt;model&lt;/script&gt;"));
    assert!(!html.contains("<script>model</script>"));
    assert!(!html.contains("hashed-e2e"), "Key Hash 不可進入 HTML");
    assert!(html.contains("查看不同時間的紀錄"));
    assert!(html.contains("data-time-start"));
    assert!(html.contains(r#"id="panel-records""#));
    assert!(html.contains("req-e2e"));
    let keys =
        fs::read_to_string(directory.path().join("virtual_keys.csv")).expect("Virtual Key CSV");
    assert!(keys.contains("'=unsafe-alias"));
}

#[tokio::test(flavor = "multi_thread")]
async fn returns_nonzero_without_exposing_error_response_or_key() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/spend/logs/v2"))
        .respond_with(ResponseTemplate::new(401).set_body_string("private upstream response body"))
        .mount(&server)
        .await;
    let directory = tempdir().expect("temporary output directory");
    let output = Command::new(cargo_bin!("litellm-reporter"))
        .args([
            "generate",
            "--day",
            "2026-07-23",
            "--timezone",
            "UTC",
            "--output-dir",
        ])
        .arg(directory.path())
        .env("LITELLM_REPORTER_BASE_URL", server.uri())
        .env("LITELLM_REPORTER_API_KEY", SYNTHETIC_KEY)
        .output()
        .expect("binary should run");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(stderr.contains("認證失敗"));
    assert!(!stderr.contains("private upstream response body"));
    assert!(!stderr.contains(SYNTHETIC_KEY));
}

#[tokio::test(flavor = "multi_thread")]
async fn generates_a_date_range_report_for_time_switching() {
    let server = MockServer::start().await;
    mount_success_mocks(&server).await;

    let directory = tempdir().expect("temporary output directory");
    let output = Command::new(cargo_bin!("litellm-reporter"))
        .args([
            "generate",
            "--from",
            "2026-07-01",
            "--to",
            "2026-07-23",
            "--timezone",
            "UTC",
            "--output-dir",
        ])
        .arg(directory.path())
        .env("LITELLM_REPORTER_BASE_URL", server.uri())
        .env("LITELLM_REPORTER_API_KEY", SYNTHETIC_KEY)
        .output()
        .expect("binary should run");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let overview = fs::read_to_string(directory.path().join("overview.csv")).expect("overview CSV");
    assert!(overview.contains("2026-07-23,2026-07-01,2026-07-23,UTC"));

    let html = fs::read_to_string(directory.path().join("report.html")).expect("HTML report");
    assert!(html.contains("2026-07-01 – 2026-07-23"));
    assert!(html.contains(r#"value="2026-07-01T00:00""#));
    assert!(html.contains(r#"value="2026-07-23T23:59""#));
    assert!(html.contains(r#"data-time-preset="30d""#));
    assert!(!html.contains("hashed-e2e"));
    assert!(!html.contains(SENSITIVE_PROMPT));
    assert!(!html.contains(SENSITIVE_RESPONSE));
}
