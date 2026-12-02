//! 動作確認用: ファイルを読み込み、格納した Map を表示する
//!
//! ```bash
//! cargo run --example dump -- tests/fixtures/example1.conf
//! # スキーマで検証する（違反があればすべて表示し、終了コード 1 で終わる）
//! cargo run --example dump -- tests/fixtures/invalid.conf --schema tests/fixtures/example.schema
//! ```
//!
//! 重複キーの警告などのログは標準エラー出力に出る（`RUST_LOG` で詳細度を変えられる）。

use std::ffi::OsString;
use std::io::{self, Write};

use anyhow::{Context, bail};
use sysctl_conf::Config;
use tracing_subscriber::EnvFilter;

/// 使い方の説明
const USAGE: &str = "usage: dump <path to sysctl.conf style file> [--schema <path to schema file>]";

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .with_writer(io::stderr)
        .init();

    let (path, schema_path) = parse_args(std::env::args_os().skip(1))?;
    let config = match schema_path {
        Some(schema_path) => Config::load_with_schema(&path, &schema_path)?,
        None => Config::load(&path)?,
    };

    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{:#?}", config.root()).context("failed to write stdout")?;
    Ok(())
}

/// 引数から、設定ファイルと（任意の）スキーマファイルのパスを取り出す
fn parse_args(
    mut args: impl Iterator<Item = OsString>,
) -> anyhow::Result<(OsString, Option<OsString>)> {
    let path = args.next().context(USAGE)?;
    let schema_path = match args.next() {
        None => None,
        Some(flag) if flag == "--schema" => Some(args.next().context(USAGE)?),
        Some(_) => bail!(USAGE),
    };
    if args.next().is_some() {
        bail!(USAGE);
    }
    Ok((path, schema_path))
}
