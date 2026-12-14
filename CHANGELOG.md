# 變更記錄

本文件記錄使用者可觀察的主要變更。版本號遵循 Semantic Versioning。

* * *

## 0.1.5 - 2026-12-14

### 新增

- `generate` 新增 `--from` / `--to` 日期區間（依報表時區含首尾、最長 366 天），與既有 `--day` 單日模式互斥；CSV 彙總整個區間，`overview.csv` 新增 `start_day` / `end_day` 欄位。
- HTML 報表新增時間切換：快速區間（全部區間／最後一天／最近 24 小時／最近 7 天／最近 30 天）、前一天／後一天平移，以及開始／結束時間自由調整；總覽、SLO 與各排行依目前區間即時重算，切換結果同步到網址 `?from=...&to=...`。
- HTML 新增「逐筆紀錄」頁籤，列出目前區間全部請求，可搜尋、排序，並選擇每頁 10／20／50／100／全部筆與頁碼跳轉；分頁同樣適用於其他資料表。

### 安全

- HTML 內嵌的逐筆紀錄只含報表既有安全欄位，不含 API Key、Key Hash、Prompt、Response 或完整 Metadata；Virtual Key 分組改用不透明序號，無法反推出 Hash。

### 變更

- 儲存庫已切成獨立 repo（es94111/litellm-reporter），npm postinstall 下載來源、README、報表頁尾與安全通報管道全部改指向新 repo；GitHub Release 資產改由新 repo 發布。

* * *

## 0.1.4 - 2026-07-23

### 改善

- `generate --output-dir` 的預設值改為 `./reports`。
- `--base-url` 與 `LITELLM_REPORTER_BASE_URL` 均未設定、為空字串或僅含空白時，改用 `http://127.0.0.1:4000/`。
- 移除 Virtual Key 排行的補強說明文字，且不再為空白說明輸出多餘的段落元素。

* * *

## 0.1.3 - 2026-07-23

### 新增

- 報表加入由 ImageGen 產生的「每日脈動」Logo、Favicon 與資料流環境背景，所有素材皆以 Data URI 嵌入單一 HTML 檔案。
- 總覽與排行的 Tokens 超過 100M 時顯示高對比黃色圓角標籤，超過 200M 時改為紅色圓角標籤。

### 改善

- 左上角主標題改為「LiteLLM 每日脈動」，重新設計頁首、摘要卡、SLO 狀態、資料表與頁尾的視覺層級。
- 明細導覽改為吸頂式工具列，加入分頁序號、依資料維度變化的篩選提示、結果筆數及 Home／End 鍵盤導覽。
- 最慢請求的 Request ID 改為前段字元加省略號的精簡顯示，雙擊儲存格可複製完整內容，避免完整識別值占用資料表寬度。

* * *

## 0.1.2 - 2026-07-23

### 修正

- npm 發布工作流程加入既有 Release tag 的手動觸發入口，避免由 `GITHUB_TOKEN` 建立 Release 時，後續 `release` 事件因 GitHub 防止遞迴執行規則而無法啟動 npm provenance 發布。
- npm 發布步驟移除 `NPM_TOKEN` 相依性，僅使用 npm Trusted Publishing 的 OIDC 短效憑證。

* * *

## 0.1.1 - 2026-07-23

### 改善

- HTML 報表的總成本與排行成本固定顯示兩位小數，採四捨五入處理。
- 所有百分比欄位固定顯示兩位小數，包括總覽失敗率、排行失敗率、Cache Hit 與 SLO 狀態。
- 總覽請求數、總 Token、P95 延遲，以及排行與最慢請求的時間長度加入千分號。
- 篩選輸入框加寬至 360px，縮小 placeholder 字級，並維持窄螢幕自適應。
- P95 延遲與 P95 TTFT 增加三段式狀態；60,000 ms 以上顯示警告，達到 120,000 ms 顯示超標。
- 頁尾改為顯示製作資訊、專案版本與報表產生時間，並加入官方社群與專案連結。
- `default_user_id` 在使用者欄位顯示為「預設」，並透過 `title` 屬性保留原始識別值。

### 安全

- 最慢請求的 Request ID 僅顯示前段字元，其餘內容改以遮蔽符號呈現。

### 修正

- 保留未格式化的排序值，避免千分號或百分比顯示格式影響資料表數值排序。
- 修正窄螢幕下長時間戳與搜尋輸入框造成的頁面級水平溢位。
- Release 工作流程明確指定 GitHub 儲存庫，避免未 checkout 工作目錄時無法解析發布目標。

### 測試

- 新增數值格式、警告與超標邊界、Request ID 遮蔽、預設使用者及頁尾位置測試。
- 完成桌面版與 390px 行動版的實際渲染、篩選與頁籤互動驗證。

* * *

## 0.1.0 - 2026-07-23

### 新增

- Rust 2024 跨平臺 CLI，最低支援 Rust 1.85。
- LiteLLM `v1.92.0` 以上的 `/spend/logs/v2` 分頁與一致性快照擷取。
- active 與 deleted Virtual Key 身分補強。
- 總覽、Virtual Key、使用者、模型與最慢請求彙總。
- 五份 CSV 與自包含互動式 HTML 報表。
- npm 六平臺原生執行檔下載、SHA-256 驗證與命令列轉送。
- 六 target GitHub Release 與 npm provenance 發佈工作流程。

### 安全

- 不輸出 API Key、Authorization Header、Prompt、Response、完整 Metadata 或原始 API 回應。
- Unix 輸出目錄與檔案使用限制權限，所有平臺採原子寫入。
- CSV 公式注入、HTML 跳脫、敏感錯誤輸出與 checksum 防護測試。
