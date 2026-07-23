# 貢獻指南

本專案使用 Rust 2024 Edition，最低支援 Rust 1.85。

提交變更前請執行：

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

提交訊息須遵循 Conventional Commits 1.0.0。

