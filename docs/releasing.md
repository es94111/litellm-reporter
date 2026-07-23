# 發佈程序

發佈由三個工作流程分工：

| 工作流程 | 觸發 | 作用 |
| --- | --- | --- |
| `ci.yml` | main push、Pull Request | Rust、覆蓋率、MSRV 與 npm 品質閘門 |
| `release.yml` | `v*.*.*` tag 或手動指定既有 tag | 建置六個 target、checksum 與 GitHub Release |
| `npm-publish.yml` | GitHub Release published，或手動指定既有 tag | 驗證資產後發布 npm provenance 套件 |

**不得先發佈 npm 再補 GitHub Release 資產。** `postinstall` 需要相同版本的 archive 與 `.sha256` 已可下載。

* * *

## 發佈前設定

GitHub Repository 應為 `doggy8088/litellm-reporter`。

npm 建議設定 Trusted Publisher：

| 欄位 | 值 |
| --- | --- |
| Organization or user | `doggy8088` |
| Repository | `litellm-reporter` |
| Workflow filename | `npm-publish.yml` |
| Allowed action | `npm publish` |

Trusted Publisher 需要 GitHub hosted runner、Node.js `22.14.0` 以上、npm `11.5.1` 以上與 `id-token: write`。工作流程使用 Node.js 24 並更新 npm。

若套件尚不存在而無法預先建立 Trusted Publisher，可暫時建立最小權限的 npm granular access token，存為 Repository Secret `NPM_TOKEN` 完成首次發佈；建立 Trusted Publisher 後應撤銷該 token。

* * *

## 版本更新

版本必須同時一致：

- `Cargo.toml`
- `Cargo.lock` 的 `litellm-reporter` package
- `package.json`
- `package-lock.json`
- `CHANGELOG.md`

更新後檢查：

```sh
cargo metadata --locked --no-deps --format-version 1
node -p "require('./package.json').version"
node -p "require('./package-lock.json').version"
```

Release workflow 會再次比對 tag、Cargo 與兩份 npm 檔案；不一致便中止。

* * *

## 本機驗收

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo llvm-cov --all-features --fail-under-lines 80
rustup run 1.85.0 cargo check --locked --all-features
npm test
npm pack --dry-run
```

`npm/prepublish-check.cjs` 會實際查詢 GitHub Release，因此只能在對應版本的十二個資產發布後執行：

```sh
node npm/prepublish-check.cjs
```

* * *

## Git tag 與 GitHub Release

完成版本提交後建立 annotated tag：

```sh
git tag -a v0.1.0 -m 'v0.1.0'
git push origin main
git push origin v0.1.0
```

`release.yml` 會產生：

```text
litellm-reporter-aarch64-apple-darwin.tar.xz
litellm-reporter-aarch64-apple-darwin.tar.xz.sha256
litellm-reporter-x86_64-apple-darwin.tar.xz
litellm-reporter-x86_64-apple-darwin.tar.xz.sha256
litellm-reporter-aarch64-unknown-linux-musl.tar.xz
litellm-reporter-aarch64-unknown-linux-musl.tar.xz.sha256
litellm-reporter-x86_64-unknown-linux-musl.tar.xz
litellm-reporter-x86_64-unknown-linux-musl.tar.xz.sha256
litellm-reporter-aarch64-pc-windows-msvc.zip
litellm-reporter-aarch64-pc-windows-msvc.zip.sha256
litellm-reporter-x86_64-pc-windows-msvc.zip
litellm-reporter-x86_64-pc-windows-msvc.zip.sha256
```

工作流程要求正好十二個檔案。重跑同一 tag 時會覆寫既有 Release 資產，不會建立第二個 Release。

* * *

## npm 發佈

由使用者 token 發布 GitHub Release 時，`release.published` 會觸發
`npm-publish.yml`。若 Release 是由 `GITHUB_TOKEN` 建立，GitHub 的遞迴
防護不會產生後續 workflow run，必須手動指定已發布的 tag：

```sh
gh workflow run npm-publish.yml --ref v0.1.2 -f tag=v0.1.2
```

工作流程會：

1. 依 Release tag checkout。
2. 驗證 package 與 lock 版本。
3. 執行 npm wrapper 測試與 `npm pack --dry-run`。
4. 以 HEAD 請求確認十二個 GitHub Release 資產。
5. 執行 `npm publish --provenance --access public`。

發佈後可在乾淨環境驗證：

```sh
npm view litellm-reporter version
npx litellm-reporter --version
npm audit signatures
```

* * *

## 失敗處理

- 任一 target 建置失敗：不建立 GitHub Release。
- 任一 archive 或 checksum 缺少：不建立 GitHub Release。
- GitHub Release 已發布但 npm 資產檢查失敗：修復同一 tag 的 Release 資產後重跑 npm workflow，不遞增版本。
- npm 已成功發佈：該版本不可覆寫；後續修正必須使用新版本。
- checksum 不符：不得略過驗證，必須重新建置並替換 archive 與 checksum。

發佈工作流程不建立 GitHub Repository，也不替維護者建立 npm 帳號或套件擁有權。
