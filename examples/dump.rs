//! 動作確認用: ファイルを読み込み、格納した Map を表示する
//!
//! ```bash
//! cargo run --example dump -- tests/fixtures/example1.conf
//! ```
//!
//! 重複キーの警告などのログは標準エラー出力に出る（`RUST_LOG` で詳細度を変えられる）。

use std::io::{self, Write};

use anyhow::Context;
use tracing_subscriber::EnvFilter;

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .with_writer(io::stderr)
        .init();

    let path = std::env::args_os()
        .nth(1)
        .context("usage: dump <path to sysctl.conf style file>")?;
    let config = sysctl_conf::Config::load(&path)?;

    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{:#?}", config.root()).context("failed to write stdout")?;
    Ok(())
}
