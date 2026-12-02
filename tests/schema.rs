//! スキーマファイルと設定ファイルを一緒に読み込み、検証できることを確かめる

use std::path::{Path, PathBuf};

use sysctl_conf::{Config, LoadError, SchemaParseErrorKind, ValidationErrorKind, ValueType};

/// テスト用の入力ファイルのパスを返す
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn loads_config_that_conforms_to_schema() {
    let config =
        Config::load_with_schema(fixture("valid.conf"), fixture("example.schema")).unwrap();

    assert_eq!(config.get("retry"), Some("3"));
    assert_eq!(config.get("log.file"), Some("/var/log/console.log"));
}

#[test]
fn reports_all_violations_with_config_path() {
    // Arrange
    let path = fixture("invalid.conf");

    // Act
    let result = Config::load_with_schema(&path, fixture("example.schema"));

    // Assert
    let Err(LoadError::Validation {
        path: error_path,
        source,
    }) = result
    else {
        panic!("unexpected result: {result:?}");
    };
    assert_eq!(error_path, path);
    let violations: Vec<(&str, &ValidationErrorKind)> = source
        .errors()
        .iter()
        .map(|error| (error.key(), error.kind()))
        .collect();
    assert_eq!(
        violations,
        vec![
            (
                "debug",
                &ValidationErrorKind::TypeMismatch {
                    expected: ValueType::Bool,
                    value: "yes".to_owned()
                }
            ),
            ("lgo.file", &ValidationErrorKind::UndefinedKey),
            (
                "retry",
                &ValidationErrorKind::TypeMismatch {
                    expected: ValueType::Integer,
                    value: "three".to_owned()
                }
            ),
        ]
    );
}

#[test]
fn returns_schema_parse_error_with_schema_path_and_line() {
    let schema_path = fixture("broken.schema");

    let result = Config::load_with_schema(fixture("valid.conf"), &schema_path);

    let Err(LoadError::SchemaParse { path, source }) = result else {
        panic!("unexpected result: {result:?}");
    };
    assert_eq!(path, schema_path);
    assert_eq!(source.line(), 2);
    assert_eq!(
        source.kind(),
        &SchemaParseErrorKind::UnknownType {
            name: "int".to_owned()
        }
    );
}

#[test]
fn returns_io_error_when_schema_file_does_not_exist() {
    let schema_path = fixture("does-not-exist.schema");

    let result = Config::load_with_schema(fixture("valid.conf"), &schema_path);

    assert!(
        matches!(&result, Err(LoadError::Io { path, .. }) if *path == schema_path),
        "unexpected result: {result:?}"
    );
}
