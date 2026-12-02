//! 問題文の入力例をファイルから読み込み、期待値の Map と一致することを確かめる

use std::path::{Path, PathBuf};

use sysctl_conf::{Config, LoadError, Table, Value};

/// テスト用の入力ファイルのパスを返す
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// 文字列の値を作る
fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

/// キーと値の組から表を作る
fn table<const N: usize>(entries: [(&str, Value); N]) -> Table {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

#[test]
fn loads_example_1() {
    // Arrange
    let expected = table([
        ("endpoint", string("localhost:3000")),
        ("debug", string("true")),
        (
            "log",
            Value::Table(table([("file", string("/var/log/console.log"))])),
        ),
    ]);

    // Act
    let config = Config::load(fixture("example1.conf")).unwrap();

    // Assert
    assert_eq!(config.root(), &expected);
}

#[test]
fn loads_example_2_and_skips_comment_line() {
    let expected = table([
        ("endpoint", string("localhost:3000")),
        (
            "log",
            Value::Table(table([
                ("file", string("/var/log/console.log")),
                ("name", string("default.log")),
            ])),
        ),
    ]);

    let config = Config::load(fixture("example2.conf")).unwrap();

    assert_eq!(config.root(), &expected);
    assert_eq!(
        config.get("debug"),
        None,
        "commented-out key must not be loaded"
    );
}

#[test]
fn gets_nested_value_by_dotted_key() {
    let config = Config::load(fixture("example2.conf")).unwrap();

    assert_eq!(config.get("log.name"), Some("default.log"));
    assert_eq!(config.get("log"), None, "a table is not a string value");
}

#[test]
fn returns_io_error_with_path_when_file_does_not_exist() {
    let path = fixture("does-not-exist.conf");

    let result = Config::load(&path);

    assert!(
        matches!(&result, Err(LoadError::Io { path: error_path, .. }) if *error_path == path),
        "unexpected result: {result:?}"
    );
}

#[test]
fn returns_parse_error_with_path_when_file_is_invalid() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("invalid.conf");
    std::fs::write(&path, "endpoint = localhost:3000\nno separator\n").unwrap();

    let result = Config::load(&path);

    match result {
        Err(LoadError::Parse {
            path: error_path,
            source,
        }) => {
            assert_eq!(error_path, path);
            assert_eq!(source.line(), 2);
        }
        other => panic!("unexpected result: {other:?}"),
    }
}
