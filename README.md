# LiteLLM Reporter

`litellm-reporter` 是以 Rust 重新開發的跨平臺 LiteLLM Spend Log 報表工具。它會從 LiteLLM 管理 API 擷取一致的單日或日期區間快照，產生五份 CSV 與一份不依賴外部資源的互動式 HTML 報表。HTML 內可切換時間區間，查看不同時間的總覽、SLO、排行與逐筆紀錄。

**工具不會輸出 API Key、Authorization Header、Prompt、Response、完整 Metadata 或原始 API 回應。**

目前版本：`0.1.3`

授權：[MIT](LICENSE)

* * *

## 支援範圍

| 作業系統 | CPU | Rust target | npm Release 資產 |
| --- | --- | --- | --- |
| macOS | Apple Silicon | `aarch64-apple-darwin` | `.tar.xz` |
| macOS | Intel x64 | `x86_64-apple-darwin` | `.tar.xz` |
| Linux musl | ARM64 | `aarch64-unknown-linux-musl` | `.tar.xz` |
| Linux musl | x64 | `x86_64-unknown-linux-musl` | `.tar.xz` |
| Windows | ARM64 | `aarch64-pc-windows-msvc` | `.zip` |
| Windows | x64 | `x86_64-pc-windows-msvc` | `.zip` |

需求：

- LiteLLM `v1.92.0` 以上。
- Proxy Admin、Proxy Admin Viewer，或同時具備 Spend Log 與 Key List 讀取權限的 API Key。
- 從原始碼建置時需要 Rust `1.85` 以上。
- npm 安裝時需要 Node.js `18` 以上。

本工具只使用 `/spend/logs/v2` 與 `/key/list`，不會改用已棄用且沒有分頁的 `/spend/logs`。

* * *

## LiteLLM 最小權限

建議將報表專用金鑰所屬使用者設為 `proxy_admin_viewer`，或配置具備等效全域唯讀能力的自訂角色；不要使用可修改伺服器設定的 `proxy_admin`。

金鑰的 `allowed_routes` 只需包含：

```json
{
  "allowed_routes": [
    "/spend/logs/v2",
    "/key/list"
  ]
}
```

在 LiteLLM Admin UI 編輯金鑰時，可直接在 `Allowed Routes` 欄位填入：

```text
/spend/logs/v2, /key/list
```

若只能使用 `Key Type` 預設選項，請選擇 `Management`。`AI APIs` 不包含上述兩個端點，會使報表無法取得 Spend Log；`Full Access` 則會開放本工具不需要的 AI API 與其他路由，不符合最小權限原則。

路由允許清單與 RBAC 是兩層獨立檢查：

- `allowed_routes` 決定金鑰可呼叫哪些路由。
- `proxy_admin_viewer` 或等效角色決定是否可以讀取全域 Spend Log 與 Key List。
- 只有路由允許清單而沒有對應 RBAC 權限，請求仍會收到 HTTP 401 或 403。

若使用 `--identity-enrichment off`，工具不會呼叫 `/key/list`，此時可將允許清單進一步縮減為：

```json
{
  "allowed_routes": [
    "/spend/logs/v2"
  ]
}
```

此設定只會產生 Spend Log 已有欄位可支援的報表內容，不會補入 Key List 的身分資訊。

* * *

## 安裝

全域安裝：

```sh
npm install --global litellm-reporter
```

直接執行：

```sh
npx litellm-reporter generate --day yesterday
```

npm 的 `postinstall` 會從 `es94111/litellm-reporter` GitHub Release 下載目前版本與平臺對應的原生執行檔。安裝器會先下載同名 `.sha256`，驗證成功後才解壓及安裝；Release 缺少資產或 checksum 不符時會中止。

從原始碼建置：

```sh
git clone https://github.com/es94111/litellm-reporter.git
cd litellm-reporter
cargo build --release --locked
./target/release/litellm-reporter --version
```

* * *

## 快速開始

```sh
export LITELLM_REPORTER_BASE_URL='https://litellm.example.com'
export LITELLM_REPORTER_API_KEY='<管理讀取金鑰>'

litellm-reporter generate \
  --day yesterday \
  --timezone Asia/Taipei \
  --output-dir ./reports
```

若要在網頁中切換不同日期與時間查看紀錄，產生報表時先指定較長區間（最長 366 天）：

```sh
litellm-reporter generate \
  --from 2026-12-01 \
  --to 2026-12-14 \
  --timezone Asia/Taipei \
  --output-dir ./reports
```

開啟 `reports/report.html` 後，預設顯示「今天」，可用「今天／全部區間／最近 24 小時／最近 7 天／最近 30 天」快速切換、用「前一天／後一天」平移目前視窗，或直接調整開始與結束時間（報表時區，結束時間含該分鐘）。總覽、SLO、Virtual Key／使用者／模型排行、最慢請求與逐筆紀錄都會依目前區間即時重算；逐筆紀錄可搜尋、排序，並選擇每頁 10／20／50／100／全部筆。切換結果也會寫入網址的 `?from=...&to=...`，方便分享同一視角。Virtual Key 排行可點 Alias 展開該金鑰最近 5 筆請求；使用者排行可點使用者展開各模型統計（請求數、Token、費用、失敗/總請求）。若部署包裝以專用 meta 標記定期更新，網頁會原地抓取新資料，不重新載入、畫面不切換。

網頁是自包含的靜態檔案，不含 API Key、也不會連回 LiteLLM，因此只能切換產生報表時已抓取的區間；要看區間外的紀錄，請以新的 `--from` / `--to` 重新產生。

成功時會回報納入的記錄數、輸出檔案數與目錄，不會回顯 API Key。

若不希望把金鑰放在執行程序的環境變數，可透過標準輸入傳入：

```sh
printf '%s' "$LITELLM_ADMIN_KEY" \
  | litellm-reporter generate \
      --api-key-stdin \
      --base-url 'https://litellm.example.com' \
      --day yesterday
```

`--api-key-stdin` 與 `LITELLM_REPORTER_API_KEY` 不可同時使用。CLI 刻意不提供 `--api-key`，避免明文金鑰進入程序參數與 Shell 歷史。

* * *

## CLI

```text
litellm-reporter generate [OPTIONS]
```

| 參數 | 預設值 | 說明 |
| --- | --- | --- |
| `--day YYYY-MM-DD\|today\|yesterday` | `today` | 依指定時區選取單一本地日；與 `--from`/`--to` 不可同時使用 |
| `--from YYYY-MM-DD\|today\|yesterday` | 無 | 區間起始本地日（含）；須與 `--to` 同時使用，區間最長 366 天 |
| `--to YYYY-MM-DD\|today\|yesterday` | 無 | 區間結束本地日（含）；須與 `--from` 同時使用 |
| `--timezone IANA_TIMEZONE` | `Asia/Taipei` | 例如 `Asia/Taipei`、`America/New_York` |
| `--output-dir PATH` | `./reports` | 報表輸出目錄 |
| `--format all\|csv\|html` | `all` | 產生全部、僅 CSV 或僅 HTML |
| `--base-url URL` | `http://127.0.0.1:4000/` | 也可使用 `LITELLM_REPORTER_BASE_URL`；未設定或值為空白時使用預設值 |
| `--api-key-stdin` | 關閉 | 從標準輸入讀取 API Key |
| `--identity-enrichment best-effort\|required\|off` | `best-effort` | 控制 `/key/list` 身分補強 |
| `--exclude-user-id VALUE` | 無 | 依完整 User ID 排除，可重複 |
| `--exclude-key-alias VALUE` | 無 | 依完整 Key Alias 排除，可重複 |
| `--slo-config PATH` | 內建門檻 | 讀取自訂 SLO JSON |

身分補強策略：

| 模式 | 行為 |
| --- | --- |
| `best-effort` | Key List 失敗時顯示警告，仍使用 Spend Log 既有欄位產生報表 |
| `required` | Key List 失敗時中止，適合要求完整身分資料的流程 |
| `off` | 不呼叫 Key List，只使用 Spend Log |

`/key/list` 會分別讀取 active 與 deleted Key。相同 Key Hash 同時出現時以 active 資料優先；Spend Log 已有欄位又優先於 Key List 補值。

* * *

## 日期與一致性

指定日期（單日，或 `--from` / `--to` 含首尾的區間）會先依 IANA 時區計算本地日，再轉成 UTC 左閉右開區間：

```text
start_utc <= startTime < end_utc
```

因此夏令時間切換日可能是 23 或 25 小時，不能假設每個報表日固定為 24 小時。即使 LiteLLM 的 `end_date` 是包含式，Client 仍會在正規化後套用上述區間，避免把次日零點納入。

Spend Log 每頁最多讀取 100 筆，並驗證：

- `total`、`page`、`page_size` 與 `total_pages`。
- 累計筆數與 Request ID 唯一性。
- `request_id`、`startTime`、`endTime`、`spend` 與 `total_tokens` 等必要欄位。
- 完整快照連續讀取兩次後內容一致。

HTTP 429、5xx 與傳輸錯誤會有限次重試。若分頁期間資料持續改變，三輪快照仍不一致便中止，不會產生看似完整但實際混合不同時間點的報表。

* * *

## 輸出

`--format all` 會產生：

| 檔案 | 內容 |
| --- | --- |
| `overview.csv` | 日期、UTC 邊界與全站總覽 |
| `virtual_keys.csv` | Virtual Key、使用者、Team、Organization 與用量排行 |
| `users.csv` | 使用者用量排行 |
| `models.csv` | 模型與 Provider 用量排行 |
| `slow_requests.csv` | 最慢 100 筆請求 |
| `report.html` | 自包含的總覽、SLO 與可篩選排序資料表，可切換時間區間並查看逐筆紀錄 |

核心指標包括：

- 請求成功數、失敗數與失敗率。
- Decimal 成本與 Prompt、Completion、總 Token。
- 平均、P50、P95、P99、最大延遲。
- P50、P95 TTFT。
- Cache Hit 數量與比例。
- 重試次數。
- 平均與 P95 LiteLLM overhead。
- 依請求開始與結束時間計算的尖峰並行數。

百分位數採最近順位法。排行先依成本由高至低、再依請求數由高至低，最後以穩定字串鍵決定順序。所有成本運算使用 Decimal，避免二進位浮點累加誤差。

CSV 彙總的是整個選取區間；HTML 初始顯示整個區間，之後可在頁面內縮小或平移時間視窗重算。HTML 的 CSS、JavaScript、圖示語意與預設 SLO 都編譯進原生執行檔，不會載入 CDN 或遠端資源。為了能在瀏覽器內依時間重算，HTML 會內嵌區間內每筆請求的安全欄位（Request ID、Alias、使用者、模型、狀態、時間、成本與 Token 等），但不含 API Key、Key Hash、Prompt、Response 或完整 Metadata；Virtual Key 分組只用不透明序號維持。CSV 文字若以 `=`、`+`、`-`、`@`、Tab 或 CR 開頭，會加上單引號以降低試算表公式注入風險。

Unix 輸出目錄會設為 `0700`，輸出檔案設為 `0600`。所有支援平臺都先寫入暫存檔並同步，再以原子替換提交。

* * *

## SLO 設定

內建門檻：

```json
{
  "p95_latency_ms": 120000,
  "p95_ttft_ms": 120000,
  "failure_rate_percent": "5",
  "p95_litellm_overhead_ms": 500
}
```

可複製 [`docs/slo-config.example.json`](docs/slo-config.example.json) 後調整：

```sh
litellm-reporter generate \
  --day yesterday \
  --slo-config ./slo-config.json
```

四個欄位都必須存在且型別正確。P95 延遲與 P95 TTFT 從 60,000 ms 起顯示警告，達到各自設定的門檻時顯示超標；內建超標門檻皆為 120,000 ms。SLO 只影響 HTML 狀態顯示，不會篩除或修改原始彙總。

* * *

## 安全與隱私

- API Key 只用於目前程序的 Authorization Header，內部以秘密字串保存，除錯輸出固定遮蔽。
- API 錯誤不會附帶原始回應 Body，避免伺服器回應中的敏感資料進入終端機或 CI 記錄。
- Key Hash 只用於記憶體內身分關聯，不會序列化到 CSV 或 HTML；HTML 的 Virtual Key 分組序號無法反推出 Hash。
- 報表包含 Alias、User ID、Email、Team、Organization 與 Request ID，HTML 更包含區間內全部逐筆紀錄，仍可能屬於內部或個人資料；應依組織規範保存與傳送，區間越長檔案越大、涵蓋資料越多。
- 排除規則在彙總前套用，且只做完整字串比對。

安全問題與通報方式請參閱 [SECURITY.md](SECURITY.md)。

* * *

## 限制

本專案不包含：

- PostgreSQL 直連。
- Azure Blob 上傳。
- Caddy 設定。
- Discord 通知。
- LiteLLM 設定或金鑰的建立、更新、撤銷。

它是唯讀報表工具，不會修改 LiteLLM 伺服器狀態。

* * *

## 開發

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo llvm-cov --all-features --fail-under-lines 80
npm test
npm pack --dry-run
```

架構與資料邊界請參閱 [docs/architecture.md](docs/architecture.md)，發佈程序請參閱 [docs/releasing.md](docs/releasing.md)，貢獻規則請參閱 [CONTRIBUTING.md](CONTRIBUTING.md)。
