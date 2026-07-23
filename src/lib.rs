//! `litellm-reporter` 的可重用核心。

pub mod api;
pub mod cli;
pub mod csv_report;
pub mod html_report;
pub mod identity;
pub mod report;

/// 套件版本。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
