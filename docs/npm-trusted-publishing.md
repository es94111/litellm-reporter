# npm Trusted Publishing 設定

研究日期：2026-07-23

**目前可直接為 `litellm-reporter` 設定 Trusted Publisher；`0.1.0` 已存在於 npm registry，不得重新發佈，應從下一個新版本驗證 OIDC 與 provenance。**

截至研究時點，npm registry 顯示 `litellm-reporter@0.1.0` 已於
`2026-07-23T08:45:43Z` 發佈，`latest` 指向 `0.1.0`。查詢結果沒有
`dist.attestations`，因此該版本沒有可由 registry 提供的 provenance
attestation。npm 規定既有的套件名稱與版本組合不可再次使用，即使先
unpublish 也不能重用；因此不可用重跑 `0.1.0` 的方式補上 provenance。

來源：

- [npm publish：既有名稱與版本組合不可重新發佈](https://docs.npmjs.com/commands/npm-publish/)
- [npm 套件頁面：litellm-reporter](https://www.npmjs.com/package/litellm-reporter)
- [npm：檢視套件 provenance](https://docs.npmjs.com/viewing-package-provenance/)

* * *

## npmjs.com 精確設定值

登入 npmjs.com 後，依序開啟 `Packages` → `litellm-reporter` → `Settings` →
`Trusted publishing`，選擇 `GitHub Actions`，填入：

| npmjs.com 欄位 | 本專案應填值 | 說明 |
| --- | --- | --- |
| Organization or user | `doggy8088` | 這是 GitHub 儲存庫擁有者，不是 npm 使用者名稱 |
| Repository | `litellm-reporter` | 只填儲存庫名稱 |
| Workflow filename | `npm-publish.yml` | 只填檔名，不填 `.github/workflows/` 路徑 |
| Environment name | 留空 | 目前 publish job 沒有設定 GitHub Environment |
| Allowed actions | 只選 `npm publish` | 現有工作流程執行 `npm publish`，未使用 staged publishing |

**所有欄位都必須與 GitHub OIDC claims 完全一致，且區分大小寫。**
Workflow filename 必須包含 `.yml` 或 `.yaml` 副檔名，且該檔案必須位於
`.github/workflows/`。2026-05-20 之後建立的設定至少要明確選取一項
Allowed action；本專案依最小權限原則只需選 `npm publish`。每個 npm
套件同一時間只能設定一個 Trusted Publisher。

來源：

- [npm：設定 GitHub Actions Trusted Publisher 的欄位與限制](https://docs.npmjs.com/trusted-publishers/)

### 首次發佈限制

**全新且尚未存在於 npm registry 的套件，不能先建立 Trusted Publisher 再完成首次發佈。**
npm CLI 的 `npm trust` 官方前置條件明定套件必須已存在；npmjs.com 的
設定入口也位於既有套件的 Settings。因此新套件必須先以其他受支援的
驗證方式完成一次 bootstrap 發佈，再建立 Trusted Publisher。

本專案已經完成 `0.1.0` 的 bootstrap 發佈，所以這項限制現在不再構成
阻礙。

來源：

- [npm trust：Package must exist 前置條件](https://docs.npmjs.com/cli/v11/commands/npm-trust/)

* * *

## GitHub Actions 必要設定

Trusted Publishing 的最低環境要求是：

| 項目 | 官方最低要求 | 本專案現況 | 判定 |
| --- | --- | --- | --- |
| npm CLI | `11.5.1` 以上 | 工作流程執行 `npm install --global npm@latest` | 符合，但版本會隨時間變動 |
| Node.js | `22.14.0` 以上 | `node-version: 24` | 符合 |
| Runner | GitHub-hosted runner | `ubuntu-latest` | 符合 |
| OIDC permission | `id-token: write` | 已在 workflow 層級設定 | 符合 |
| Checkout permission | `contents: read` | 已在 workflow 層級設定 | 符合 |

GitHub 官方說明指出，`id-token: write` 只允許工作流程向 GitHub OIDC
provider 取得 JWT，**不等於授予 GitHub 資源的寫入權限**。

來源：

- [npm：Trusted Publishing 的 Node.js、npm CLI 與 runner 要求](https://docs.npmjs.com/trusted-publishers/)
- [GitHub：OIDC 所需的 `id-token: write` 權限](https://docs.github.com/en/actions/reference/security/oidc)

### `NODE_AUTH_TOKEN` 與 `NPM_TOKEN`

**Trusted Publishing 的 publish step 不應設定 `NODE_AUTH_TOKEN`，也不需要建立 `NPM_TOKEN` GitHub Secret。**
npm CLI 會先偵測 OIDC 環境並使用短效憑證，只有無法使用 OIDC 時才退回
傳統 token。npm 的 GitHub Actions Trusted Publishing 官方範例在
`npm publish` step 沒有設定 token。

現有 [npm-publish.yml](../.github/workflows/npm-publish.yml) 的 publish
step 仍有：

```yaml
env:
  NODE_AUTH_TOKEN: ${{ secrets.NPM_TOKEN }}
```

應在下一次版本發佈前移除這個 `env` 區塊。不要用空字串 secret 當成
Trusted Publishing 的設定；Trusted Publishing 的驗證來源是 OIDC 與
npmjs.com 的 trust relationship。

若未來 `npm ci` 必須下載私有相依套件，Trusted Publishing 不會替
`install` 或 `ci` 提供權限。此時只在安裝 step 使用唯讀 granular token，
例如 `NODE_AUTH_TOKEN: ${{ secrets.NPM_READ_TOKEN }}`，不要把該 token
提供給 publish step。本專案目前沒有私有 npm 相依套件，不需要這項例外。

來源：

- [npm：OIDC 優先於傳統 token，及無 token 的 GitHub Actions 範例](https://docs.npmjs.com/trusted-publishers/)
- [npm：私有相依套件只使用唯讀 token](https://docs.npmjs.com/trusted-publishers/#handling-private-dependencies)

### Provenance

GitHub Actions 或 GitLab CI/CD 透過 Trusted Publishing 發佈時，npm
會自動產生 provenance attestation，不需要 `--provenance`。現有命令
保留 `--provenance` 仍可明確表達意圖，但不是 OIDC 的必要條件。

自動 provenance 必須同時符合：

- 透過 Trusted Publishing OIDC 發佈。
- 原始碼儲存庫為 public。
- npm 套件為 public。

本專案 GitHub 儲存庫目前為 public，工作流程也使用
`--access public`，因此下一版由 Trusted Publishing 成功發佈時符合
自動 provenance 條件。若未來把 GitHub 儲存庫改為 private，OIDC
Trusted Publishing 仍可發佈，但 npm 不會產生 provenance。

來源：

- [npm：Trusted Publishing 的自動 provenance 與 public 儲存庫限制](https://docs.npmjs.com/trusted-publishers/#automatic-provenance-generation)
- [npm：provenance 的用途與驗證方式](https://docs.npmjs.com/generating-provenance-statements/)

* * *

## Workflow 與 Environment 限制

目前 [npm-publish.yml](../.github/workflows/npm-publish.yml) 直接由
`release.published` 事件觸發，不是 reusable workflow，且 publish job
沒有 `environment`。因此 npmjs.com 的 Workflow filename 應填
`npm-publish.yml`，Environment name 應留空。

如果之後要使用 GitHub Environment，例如 `npm`，必須同時完成兩項變更：

```yaml
jobs:
  publish:
    environment: npm
```

並把 npmjs.com 的 Environment name 改成完全相同的 `npm`。GitHub
Environment 可增加 required reviewers、等待時間，以及分支或 tag
部署限制。若 npmjs.com 填了 Environment name，但 job 沒有相同的
`environment`，OIDC claims 不會符合設定。

使用 `workflow_call` 或手動呼叫型工作流程時，npm 可能驗證 calling
workflow，而非實際放置 `npm publish` 的 called workflow；父、子工作流程
也都可能需要 `id-token: write`。本專案現行的直接
`release.published` 觸發不受這項 reusable workflow 限制影響。

來源：

- [npm：Environment、reusable workflow 與 calling workflow 限制](https://docs.npmjs.com/trusted-publishers/)
- [GitHub：Environment protection rules](https://docs.github.com/en/actions/reference/workflows-and-actions/deployments-and-environments)
- [GitHub：在 job 指定 Environment](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/deploy-to-environment)

* * *

## 本次 `ENEEDAUTH` 的可驗證原因

GitHub Actions run `29991202586` 的 publish step 顯示
`NODE_AUTH_TOKEN:` 為空，接著回報 `ENEEDAUTH`。該次執行發生時套件尚未
存在，因而也不可能預先為它建立符合官方前置條件的 Trusted Publisher。
結果是 npm CLI 沒有可用的 OIDC trust relationship，也沒有傳統 token
可退回使用。

常見 `ENEEDAUTH` 原因如下：

- npmjs.com 尚未建立 Trusted Publisher。
- Organization or user、Repository、Workflow filename 或 Environment
  name 與 OIDC claims 不完全一致。
- Workflow filename 漏掉副檔名、誤填完整路徑，或大小寫不符。
- 工作流程或 publish job 缺少 `id-token: write`。
- 使用 self-hosted runner。
- Node.js 低於 `22.14.0` 或 npm CLI 低於 `11.5.1`。
- reusable workflow 的 calling workflow 設定不符，或父、子工作流程
  沒有完整授予 OIDC 權限。
- 錯把 Trusted Publishing 當成 `npm ci`、`npm install`、`npm whoami`
  等其他 npm 指令的通用登入方式。OIDC 只支援 `npm publish` 與
  `npm stage publish`。

npmjs.com 儲存 Trusted Publisher 設定時不會主動驗證欄位；設定錯誤通常
只會在實際發佈時出現。

來源：

- [失敗的 GitHub Actions run](https://github.com/doggy8088/litellm-reporter/actions/runs/29991202586)
- [npm：Trusted Publishing troubleshooting 與限制](https://docs.npmjs.com/trusted-publishers/#troubleshooting)

* * *

## 安全的下一次發佈程序

**不要重跑 `0.1.0` 的失敗工作流程，也不要 unpublish 後嘗試重發同一版本。**
registry 已有 `litellm-reporter@0.1.0`；重跑 publish 只會因版本衝突而
失敗，且無法替既有 tarball 補上 provenance。

建議程序：

1. 依本文件的精確欄位在 npmjs.com 建立 GitHub Actions Trusted
   Publisher。
2. 在 `main` 移除 publish step 的 `NODE_AUTH_TOKEN`／`NPM_TOKEN` env
   區塊，保留 `contents: read`、`id-token: write`、Node.js 24 與
   GitHub-hosted runner。
3. 依 [releasing.md](releasing.md) 將所有版本來源更新為新的版本。
   `v0.1.1` 已建立 GitHub Release 但未觸發 npm workflow，因此使用下一個
   patch 版本 `0.1.2` 驗證修正後的手動 tag 觸發入口。
4. 完成測試、提交、建立新的 `v0.1.2` tag，再依既有程序發布新的 GitHub
   Release。新的 `release.published` 事件會觸發 npm 工作流程。
5. 發佈後驗證：

```sh
npm view litellm-reporter@0.1.2 version
npm view litellm-reporter@0.1.2 dist.attestations --json
npm audit signatures
```

也應在 npm 套件頁確認 provenance 顯示的 Source Commit 與 Build File
都指向這個儲存庫及 `npm-publish.yml`。

GitHub 的既有 workflow run 最多可在原始執行後 30 天內重跑，且重跑會
使用原事件的相同 `GITHUB_SHA` 與 `GITHUB_REF`。這項機制只適合
「版本尚未成功進入 registry」的失敗；它不會讓已存在的 `0.1.0` 變得
可覆寫。

來源：

- [npm publish：既有版本必定發佈失敗](https://docs.npmjs.com/commands/npm-publish/)
- [GitHub：重跑使用相同 SHA 與 ref](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs)
- [npm：驗證 provenance attestations](https://docs.npmjs.com/viewing-package-provenance/)
