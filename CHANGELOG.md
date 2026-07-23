# 變更記錄

本文件記錄使用者可觀察的主要變更。版本號遵循 Semantic Versioning。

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
