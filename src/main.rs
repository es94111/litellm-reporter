use std::process::ExitCode;

use clap::Parser;
use litellm_reporter::cli::{Cli, run};

#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(summary) => {
            println!(
                "已產生 {} 筆請求的 {} 個報表檔案：{}",
                summary.records,
                summary.files,
                summary.output_dir.display()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("錯誤：{error:#}");
            ExitCode::FAILURE
        }
    }
}
