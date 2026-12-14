# 架構與資料邊界

## 元件

| 元件 | 職責 |
| --- | --- |
| `src/api.rs` | HTTPS、分頁、重試、快照一致性與安全正規化 |
| `src/identity.rs` | active／deleted Key List 擷取與身分補強 |
| `src/report.rs` | Decimal 成本、排行、百分位數與彙總 |
| `src/csv_report.rs` | 五份固定 CSV 與公式注入防護 |
| `src/html_report.rs` | 自包含 HTML、安全跳脫與 SLO 呈現 |
| `src/cli.rs` | 日期、時區、秘密輸入、排除規則與原子輸出 |
| `npm/*.cjs` | target 映射、Release 下載、checksum 與程序轉送 |

核心執行路徑：

```text
CLI
  -> 解析本地日或日期區間與 UTC 邊界
  -> /spend/logs/v2 分頁讀取
  -> 兩次快照一致性驗證
  -> /key/list active 與 deleted 身分補強
  -> 排除規則
  -> 確定性彙總
  -> CSV 與／或 HTML
  -> 原子提交輸出檔
```

* * *

## Spend Log 擷取

每一輪快照會從第 1 頁讀到 `total_pages`，並固定驗證分頁契約。所有 Request ID 在同一輪中必須唯一，最後累計筆數必須等於 `total`。

單一輪次完成後會立即再讀一次。兩次正規化結果必須完全相同才會回傳；若不一致，整輪重來，最多三輪。這項設計是為了偵測報表擷取期間持續新增或更新 Spend Log 的情況。

每個 HTTP 請求預設 timeout 為 30 秒。429、5xx 與傳輸失敗最多嘗試三次，退避基準為 200 ms。401 與 403 不重試，並分別回報認證失敗與權限不足。

* * *

## 正規化與敏感資料

API JSON 先轉為 `SpendLog`，不把任意 JSON 直接傳遞到報表層。必要欄位缺漏或型別不符會中止。

允許進入報表資料模型的 Metadata 僅限明確欄位：

- Key、Team、User 與 Organization Alias。
- User Email。
- deleted 狀態。
- 錯誤碼、重試次數與 LiteLLM overhead。
- 呼叫端明確選取且名稱不含敏感片段的純量 Metadata。

API Key Hash 只保留於 crate 內部，用於 Key List 關聯，序列化時跳過。`LiteLlmClient` 的 `Debug` 永遠只顯示 `[REDACTED]`。

* * *

## 身分選擇

Key List 先讀 active，再讀 deleted。若相同 Hash 在兩者都存在，active 資料不會被 deleted 覆蓋。套用補強時採以下優先順序：

```text
Spend Log 已有欄位 > active Key List > deleted Key List > 未識別
```

Key List 的 Metadata 只能依欄位名稱明確選取。欄位名稱為空、包含階層分隔符，或含有 `key`、`token`、`authorization`、`password`、`secret` 時會拒絕。

目前 CLI 不要求任何額外 Metadata，因此預設報表只使用固定安全欄位。

* * *

## 彙總定義

- 成功：`status` 忽略大小寫後等於 `success`。
- 失敗：總請求數減成功數。
- TTFT：`completionStartTime - startTime`，負值或缺少資料時不納入 TTFT 百分位。
- 延遲：優先使用 `request_duration_ms`；缺少時依請求起訖時間計算。
- 百分位數：最近順位法。
- 平均值：以整數毫秒四捨五入。
- 失敗率與 Cache Hit Rate：保留最多四位小數的百分比 Decimal。
- 尖峰並行：將有效請求轉成開始與結束事件；同一時間先處理結束，再處理開始，符合左閉右開區間。
- 最慢請求：延遲由高至低，Request ID 作為 tie-breaker，最多 100 筆。

Virtual Key、使用者與模型排行以成本、請求數與穩定識別鍵決定，輸入分頁或記錄順序不會改變結果。

## HTML 時間切換

HTML 是自包含靜態檔案，不含 API Key、也不連回 LiteLLM。產生報表時抓取的整個區間（`--day` 單日，或 `--from` / `--to` 最長 366 天）會以安全欄位逐筆內嵌，瀏覽器端依使用者選取的時間視窗重算總覽、SLO、排行、最慢請求與逐筆紀錄；彙總定義（Decimal 成本以 BigInt 精確加總、最近順位百分位數、左閉右開尖峰並行）與 Rust 端一致。

逐筆紀錄不含 Key Hash；Virtual Key 分組以不透明序號（依內部鍵排序編號）維持，無法反推出 Hash。時間輸入以報表時區的牆鐘時間表示，結束時間含該分鐘，瀏覽器端以 IANA 時區規則換算 UTC，夏令時間切換日邊界正確。

* * *

## 輸出安全

CSV 使用 RFC 風格欄位引用，並對可能觸發試算表公式的前綴加上單引號。HTML 文字、屬性與 script JSON 分別處理特殊字元，避免資料突破原本的解析情境。

輸出不直接覆寫既有檔案。內容先寫入同一檔案系統的暫存檔、同步後再提交；Unix 最終目錄與檔案權限分別為 `0700` 與 `0600`。

* * *

## 不在架構範圍內

本專案沒有資料庫、物件儲存、反向代理或通知元件。若要發布報表，應由外部流程在檢查輸出資料分類與存取控制後處理。
