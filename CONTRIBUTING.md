# 貢獻指南

本專案使用 Rust 2024 Edition，最低支援 Rust `1.85`。核心 API 擷取、正規化、彙總、CSV 與 HTML 產生必須維持在 Rust；JavaScript 只用於 npm 安裝包裝與 HTML 瀏覽器互動。

* * *

## 本機準備

```sh
rustup toolchain install 1.85.0 --profile minimal
cargo fetch --locked
npm ci --ignore-scripts
```

`npm ci` 必須加上 `--ignore-scripts`，否則在尚未發佈對應 GitHub Release 的開發版本上會執行下載安裝器。

* * *

## 必要檢查

提交變更前必須全部通過：

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo llvm-cov --all-features --fail-under-lines 80
npm test
npm pack --dry-run
```

最低 Rust 版本另以鎖定相依版本檢查：

```sh
rustup run 1.85.0 cargo check --locked --all-features
```

新增 API 邊界或正規化邏輯時，至少應涵蓋成功、空資料、認證、權限、限流、伺服器錯誤、逾時、畸形資料與不一致快照。新增彙總欄位時，必須同步確認 CSV、HTML、守恆性與穩定排序。

* * *

## 安全要求

- 不得把真實 API Key、Authorization Header、Prompt、Response、完整 Metadata 或原始 API 回應加入測試。
- 測試憑證只能使用明確標示為 synthetic 的假值。
- 錯誤訊息與 `Debug` 實作不得輸出秘密。
- 所有外部文字進入 HTML、JSON script block 或 CSV 前都必須使用對應情境的安全編碼。
- 不得以 `/spend/logs` 取代 `/spend/logs/v2`。

* * *

## 提交

提交訊息須遵循 Conventional Commits 1.0.0，例如：

```text
fix(api): 拒絕重複的 Request ID

在分頁合併期間驗證 Request ID 唯一性，避免重複資料進入彙總。
```

第一行應使用現在式且簡潔，正文記錄動機、影響範圍、安全考量與測試結果。Breaking Change 使用 `BREAKING CHANGE:` footer。

* * *

## 發佈相關變更

若變更 target、資產名稱、checksum 格式或 npm wrapper，必須同步更新：

- `npm/postinstall.cjs`
- `npm/prepublish-check.cjs`
- `.github/workflows/release.yml`
- `README.md`
- `docs/releasing.md`

完整程序請參閱 [docs/releasing.md](docs/releasing.md)。
