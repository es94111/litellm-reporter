# 安全政策

## 支援版本

| 版本 | 安全更新 |
| --- | --- |
| `0.1.x` | 支援 |
| `< 0.1.0` | 不支援 |

* * *

## 通報

請勿在公開 Issue、Pull Request、測試資料或記錄中提供 LiteLLM API Key、Authorization Header、Prompt、Response、完整 Metadata 或原始 API 回應。

安全問題請透過 [GitHub 私下漏洞通報](https://github.com/es94111/litellm-reporter/security/advisories/new) 私下回報，內容應包含受影響版本、可重現步驟、預期影響與已知緩解方式。通報前應移除或遮蔽所有真實憑證與個人資料。

* * *

## 安全邊界

`litellm-reporter` 是唯讀 Client，只呼叫 LiteLLM Spend Log 與 Key List API。工具不會建立、更新或刪除 LiteLLM 金鑰與其他伺服器資源。

報表刻意不包含：

- API Key 或 Authorization Header。
- 內部 Key Hash。
- Prompt 或 Response。
- 完整 Metadata。
- 原始 API 回應。

報表仍包含營運所需的 Alias、User ID、Email、Team、Organization 與 Request ID。這些欄位可能構成內部或個人資料，不應發布到公開網站、公開 Artifact 或不受控的檔案分享服務。

* * *

## 供應鏈

npm 安裝器只接受六個已定義 target，並要求 GitHub Release archive 的 SHA-256 與相鄰 `.sha256` 完全一致。npm 發佈工作流程具備 OIDC `id-token: write` 權限並產生 provenance；若使用 `NPM_TOKEN` 進行首次發佈，應使用最小範圍、可撤銷的 npm granular access token。

GitHub Release 與 npm 發佈前都會核對版本和完整資產集合。任何 checksum、資產數量或版本不一致都應視為阻斷條件。
