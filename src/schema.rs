//! スキーマファイルによる設定の検証
//!
//! スキーマファイルは1行に `キー -> 型` を1つ書く。空行と、`#` または `;` で始まる行は無視する。
//!
//! ```text
//! endpoint -> string
//! debug    -> bool
//! log.file -> string
//! retry    -> integer
//! ```

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::str::FromStr;

use crate::{COMMENT_PREFIXES, Config, KEY_SEPARATOR, LoadError, Value};

/// スキーマの行でキーと型を区切る記号
const TYPE_SEPARATOR: &str = "->";

/// スキーマで指定できる値の型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ValueType {
    /// 任意の文字列
    String,
    /// `true` または `false`
    Bool,
    /// 符号付き64ビットの10進整数
    Integer,
}

/// 検証のためのスキーマ（区切り付きのキーごとに、期待する型を持つ）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Schema {
    fields: BTreeMap<String, ValueType>,
}

/// スキーマの解析エラー（行番号と原因）
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {kind}")]
pub struct SchemaParseError {
    line: usize,
    kind: SchemaParseErrorKind,
}

/// スキーマの解析エラーの原因
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SchemaParseErrorKind {
    /// `->` がない
    #[error("missing '->' separator")]
    MissingSeparator,
    /// キーが空
    #[error("key is empty")]
    EmptyKey,
    /// `a..b` のように、区切りの間が空
    #[error("key `{key}` has an empty segment")]
    EmptyKeySegment {
        /// 問題のキー
        key: String,
    },
    /// 未知の型
    #[error("unknown type `{name}` (expected one of: string, bool, integer)")]
    UnknownType {
        /// 書かれていた型の名前
        name: String,
    },
    /// 同じキーが2回定義されている
    #[error("key `{key}` is defined more than once")]
    DuplicateKey {
        /// 重複したキー
        key: String,
    },
    /// `log` と `log.file` のように、値と表の両方として定義されている
    #[error("key `{key}` is defined both as a value and as a table")]
    KeyConflict {
        /// 衝突したキー
        key: String,
    },
}

/// 1つのキーについての違反
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{key}: {kind}")]
pub struct ValidationError {
    key: String,
    kind: ValidationErrorKind,
}

/// 違反の種類
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ValidationErrorKind {
    /// スキーマにあるキーが、設定にない
    #[error("required key is missing")]
    MissingKey,
    /// 設定にあるキーが、スキーマにない
    #[error("key is not defined in the schema")]
    UndefinedKey,
    /// 値が型に合わない
    #[error("expected {expected}, found {value:?}")]
    TypeMismatch {
        /// スキーマの型
        expected: ValueType,
        /// 設定の値
        value: String,
    },
    /// 値を期待したキーが、表（下位のキーを持つ）になっている
    #[error("expected {expected}, found a table")]
    UnexpectedTable {
        /// スキーマの型
        expected: ValueType,
    },
}

/// 検証で見つかった違反の一覧（キーの順。1件以上）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationErrors {
    errors: Vec<ValidationError>,
}

impl fmt::Display for ValueType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::String => "string",
            Self::Bool => "bool",
            Self::Integer => "integer",
        })
    }
}

impl FromStr for ValueType {
    type Err = SchemaParseErrorKind;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "string" => Ok(Self::String),
            "bool" => Ok(Self::Bool),
            "integer" => Ok(Self::Integer),
            _ => Err(SchemaParseErrorKind::UnknownType {
                name: name.to_owned(),
            }),
        }
    }
}

impl ValueType {
    /// 値がこの型として妥当かを返す
    fn accepts(self, value: &str) -> bool {
        match self {
            Self::String => true,
            Self::Bool => matches!(value, "true" | "false"),
            Self::Integer => value.parse::<i64>().is_ok(),
        }
    }
}

impl Schema {
    /// スキーマの文字列を解析する
    ///
    /// # Errors
    ///
    /// 文法に合わない行がある場合に [`SchemaParseError`] を返す。
    pub fn parse(text: &str) -> Result<Self, SchemaParseError> {
        let mut schema = Self::default();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with(COMMENT_PREFIXES) {
                continue;
            }
            schema.add_field(line).map_err(|kind| SchemaParseError {
                line: index + 1,
                kind,
            })?;
        }
        Ok(schema)
    }

    /// スキーマファイルを読み込んで解析する
    ///
    /// # Errors
    ///
    /// ファイルを読めない場合は [`LoadError::Io`]、解析できない場合は [`LoadError::SchemaParse`] を返す。
    pub fn load(path: impl AsRef<Path>) -> Result<Self, LoadError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|source| LoadError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&text).map_err(|source| LoadError::SchemaParse {
            path: path.to_path_buf(),
            source,
        })
    }

    /// 設定がスキーマに従っているかを検証する
    ///
    /// # Errors
    ///
    /// 違反がある場合に、すべての違反を集めた [`ValidationErrors`] を返す。
    pub fn validate(&self, config: &Config) -> Result<(), ValidationErrors> {
        let mut errors: Vec<ValidationError> = self
            .fields
            .iter()
            .filter_map(|(key, &expected)| {
                let kind = match config.get_value(key) {
                    None => ValidationErrorKind::MissingKey,
                    Some(Value::Table(_)) => ValidationErrorKind::UnexpectedTable { expected },
                    Some(Value::String(value)) if !expected.accepts(value) => {
                        ValidationErrorKind::TypeMismatch {
                            expected,
                            value: value.clone(),
                        }
                    }
                    Some(Value::String(_)) => return None,
                };
                Some(ValidationError {
                    key: key.clone(),
                    kind,
                })
            })
            .collect();

        let mut leaf_keys = Vec::new();
        collect_leaf_keys(config.root(), "", &mut leaf_keys);
        errors.extend(
            leaf_keys
                .into_iter()
                .filter(|key| !self.fields.contains_key(key))
                .map(|key| ValidationError {
                    key,
                    kind: ValidationErrorKind::UndefinedKey,
                }),
        );

        if errors.is_empty() {
            return Ok(());
        }
        // 利用者が上から順に直せるよう、キーの順に並べる
        errors.sort_by(|left, right| left.key.cmp(&right.key));
        Err(ValidationErrors { errors })
    }

    /// キーに指定された型を返す
    pub fn field_type(&self, key: &str) -> Option<ValueType> {
        self.fields.get(key).copied()
    }

    /// `キー -> 型` の1行を解析して追加する
    fn add_field(&mut self, line: &str) -> Result<(), SchemaParseErrorKind> {
        let (key, type_name) = line
            .split_once(TYPE_SEPARATOR)
            .ok_or(SchemaParseErrorKind::MissingSeparator)?;
        let key = key.trim();
        if key.is_empty() {
            return Err(SchemaParseErrorKind::EmptyKey);
        }
        if key.split(KEY_SEPARATOR).any(str::is_empty) {
            return Err(SchemaParseErrorKind::EmptyKeySegment {
                key: key.to_owned(),
            });
        }
        let value_type = type_name.trim().parse::<ValueType>()?;
        if self.fields.contains_key(key) {
            return Err(SchemaParseErrorKind::DuplicateKey {
                key: key.to_owned(),
            });
        }
        if let Some(conflict) = self.find_conflict(key) {
            return Err(SchemaParseErrorKind::KeyConflict { key: conflict });
        }
        self.fields.insert(key.to_owned(), value_type);
        Ok(())
    }

    /// 追加しようとするキーと、値・表の関係で衝突する既存のキー（短い方）を探す
    fn find_conflict(&self, key: &str) -> Option<String> {
        // 既存のキーが、新しいキーの上位にある（`log` があって `log.file` を追加する）
        let mut prefix_end = key.find(KEY_SEPARATOR);
        while let Some(end) = prefix_end {
            let prefix = &key[..end];
            if self.fields.contains_key(prefix) {
                return Some(prefix.to_owned());
            }
            prefix_end = key[end + 1..]
                .find(KEY_SEPARATOR)
                .map(|offset| end + 1 + offset);
        }
        // 新しいキーが、既存のキーの上位にある（`log.file` があって `log` を追加する）
        let child_prefix = format!("{key}{KEY_SEPARATOR}");
        self.fields
            .range(child_prefix.clone()..)
            .next()
            .filter(|(existing, _)| existing.starts_with(&child_prefix))
            .map(|_| key.to_owned())
    }
}

/// 表をたどり、末端の値を持つキーを `a.b` の形で集める
fn collect_leaf_keys(table: &crate::Table, prefix: &str, keys: &mut Vec<String>) {
    for (name, value) in table {
        let key = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}{KEY_SEPARATOR}{name}")
        };
        match value {
            Value::String(_) => keys.push(key),
            Value::Table(child) => collect_leaf_keys(child, &key, keys),
        }
    }
}

impl SchemaParseError {
    /// エラーが起きた行の番号（1始まり）を返す
    pub fn line(&self) -> usize {
        self.line
    }

    /// エラーの原因を返す
    pub fn kind(&self) -> &SchemaParseErrorKind {
        &self.kind
    }
}

impl ValidationError {
    /// 違反のあったキーを返す
    pub fn key(&self) -> &str {
        &self.key
    }

    /// 違反の種類を返す
    pub fn kind(&self) -> &ValidationErrorKind {
        &self.kind
    }
}

impl ValidationErrors {
    /// 違反の一覧を返す
    pub fn errors(&self) -> &[ValidationError] {
        &self.errors
    }
}

impl fmt::Display for ValidationErrors {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "found {} violation(s):", self.errors.len())?;
        for error in &self.errors {
            write!(formatter, "\n  - {error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ValidationErrors {}

#[cfg(test)]
mod tests {
    use super::*;

    /// スキーマの例（課題の例と同じ）
    const SCHEMA: &str =
        "endpoint -> string\ndebug -> bool\nlog.file -> string\nretry -> integer\n";

    /// 違反の (キー, 種類) の一覧を返す
    fn violations(schema: &str, config: &str) -> Vec<(String, ValidationErrorKind)> {
        let schema = Schema::parse(schema).unwrap();
        let config = Config::parse(config).unwrap();
        schema
            .validate(&config)
            .unwrap_err()
            .errors()
            .iter()
            .map(|error| (error.key().to_owned(), error.kind().clone()))
            .collect()
    }

    /// スキーマの解析に失敗したときの行番号と原因を返す
    fn schema_error(text: &str) -> (usize, SchemaParseErrorKind) {
        let error = Schema::parse(text).unwrap_err();
        (error.line(), error.kind().clone())
    }

    #[test]
    fn parses_schema_ignoring_blank_lines_and_comments() {
        let schema =
            Schema::parse("# comment\n; comment\n\n  log.file   ->  string  \nretry->integer\n")
                .unwrap();

        assert_eq!(schema.field_type("log.file"), Some(ValueType::String));
        assert_eq!(schema.field_type("retry"), Some(ValueType::Integer));
        assert_eq!(schema.field_type("debug"), None);
    }

    #[test]
    fn returns_error_when_schema_line_has_no_separator() {
        assert_eq!(
            schema_error("debug -> bool\nretry integer\n"),
            (2, SchemaParseErrorKind::MissingSeparator)
        );
    }

    #[test]
    fn returns_error_when_schema_type_is_unknown() {
        assert_eq!(
            schema_error("retry -> int\n"),
            (
                1,
                SchemaParseErrorKind::UnknownType {
                    name: "int".to_owned()
                }
            )
        );
    }

    #[test]
    fn returns_error_when_schema_key_is_empty_or_has_empty_segment() {
        assert_eq!(
            schema_error(" -> string\n"),
            (1, SchemaParseErrorKind::EmptyKey)
        );
        assert_eq!(
            schema_error("log..file -> string\n"),
            (
                1,
                SchemaParseErrorKind::EmptyKeySegment {
                    key: "log..file".to_owned()
                }
            )
        );
    }

    #[test]
    fn returns_error_when_schema_key_is_duplicated() {
        assert_eq!(
            schema_error("retry -> integer\nretry -> string\n"),
            (
                2,
                SchemaParseErrorKind::DuplicateKey {
                    key: "retry".to_owned()
                }
            )
        );
    }

    #[test]
    fn returns_error_when_schema_key_is_both_value_and_table() {
        let conflict = SchemaParseErrorKind::KeyConflict {
            key: "log".to_owned(),
        };
        assert_eq!(
            schema_error("log -> string\nlog.file -> string\n"),
            (2, conflict.clone())
        );
        assert_eq!(
            schema_error("log.file -> string\nlog -> string\n"),
            (2, conflict)
        );
    }

    #[test]
    fn does_not_treat_shared_prefix_without_separator_as_conflict() {
        assert!(Schema::parse("log -> string\nlogger -> string\n").is_ok());
    }

    #[test]
    fn accepts_config_that_conforms_to_schema() {
        let schema = Schema::parse(SCHEMA).unwrap();
        let config = Config::parse(
            "endpoint = localhost:3000\ndebug = true\nlog.file = /var/log/console.log\nretry = -3\n",
        )
        .unwrap();

        assert_eq!(schema.validate(&config), Ok(()));
    }

    #[test]
    fn accepts_only_true_and_false_as_bool() {
        let schema = "debug -> bool\n";
        for valid in ["true", "false"] {
            let config = Config::parse(&format!("debug = {valid}\n")).unwrap();
            assert_eq!(
                Schema::parse(schema).unwrap().validate(&config),
                Ok(()),
                "{valid}"
            );
        }
        for invalid in ["yes", "1", "True", ""] {
            assert_eq!(
                violations(schema, &format!("debug = {invalid}\n")),
                vec![(
                    "debug".to_owned(),
                    ValidationErrorKind::TypeMismatch {
                        expected: ValueType::Bool,
                        value: invalid.to_owned()
                    }
                )],
                "{invalid}"
            );
        }
    }

    #[test]
    fn accepts_only_i64_decimal_as_integer() {
        let schema = "retry -> integer\n";
        for valid in ["0", "42", "-3", "9223372036854775807"] {
            let config = Config::parse(&format!("retry = {valid}\n")).unwrap();
            assert_eq!(
                Schema::parse(schema).unwrap().validate(&config),
                Ok(()),
                "{valid}"
            );
        }
        for invalid in ["1.0", "ten", "9223372036854775808", "0x10", ""] {
            assert_eq!(
                violations(schema, &format!("retry = {invalid}\n")),
                vec![(
                    "retry".to_owned(),
                    ValidationErrorKind::TypeMismatch {
                        expected: ValueType::Integer,
                        value: invalid.to_owned()
                    }
                )],
                "{invalid}"
            );
        }
    }

    #[test]
    fn reports_all_violations_in_key_order() {
        let config = "endpoint = localhost:3000\ndebug = yes\nlgo.file = /var/log/a.log\nlog.file = /var/log/b.log\n";

        assert_eq!(
            violations(SCHEMA, config),
            vec![
                (
                    "debug".to_owned(),
                    ValidationErrorKind::TypeMismatch {
                        expected: ValueType::Bool,
                        value: "yes".to_owned()
                    }
                ),
                ("lgo.file".to_owned(), ValidationErrorKind::UndefinedKey),
                ("retry".to_owned(), ValidationErrorKind::MissingKey),
            ]
        );
    }

    #[test]
    fn reports_table_where_value_is_expected() {
        let config = "log.file = /var/log/a.log\n";

        assert_eq!(
            violations("log -> string\n", config),
            vec![
                (
                    "log".to_owned(),
                    ValidationErrorKind::UnexpectedTable {
                        expected: ValueType::String
                    }
                ),
                ("log.file".to_owned(), ValidationErrorKind::UndefinedKey),
            ]
        );
    }

    #[test]
    fn reports_missing_key_when_value_is_found_where_table_is_expected() {
        assert_eq!(
            violations("log.file -> string\n", "log = /var/log/a.log\n"),
            vec![
                ("log".to_owned(), ValidationErrorKind::UndefinedKey),
                ("log.file".to_owned(), ValidationErrorKind::MissingKey),
            ]
        );
    }

    #[test]
    fn formats_all_violations_in_message() {
        let schema = Schema::parse("debug -> bool\nretry -> integer\n").unwrap();
        let config = Config::parse("debug = yes\n").unwrap();

        let message = schema.validate(&config).unwrap_err().to_string();

        assert_eq!(
            message,
            "found 2 violation(s):\n  - debug: expected bool, found \"yes\"\n  - retry: required key is missing"
        );
    }
}
