//! sysctl.conf と同じ文法のファイルを解析し、入れ子の Map に格納するライブラリ

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod schema;

pub use schema::{
    Schema, SchemaParseError, SchemaParseErrorKind, ValidationError, ValidationErrorKind,
    ValidationErrors, ValueType,
};

/// 値の最大長（バイト）。sysctl.conf(5) の BUGS に記載された /proc の制限に合わせる
pub const MAX_VALUE_LENGTH: usize = 4096;

/// キーの区切りごとに入れ子にした表
pub type Table = BTreeMap<String, Value>;

/// 格納される値
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// 末端の値
    String(String),
    /// 下位のキーを持つ表
    Table(Table),
}

/// 解析した設定
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    root: Table,
}

/// 解析エラー（行番号と原因）
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {kind}")]
pub struct ParseError {
    line: usize,
    kind: ParseErrorKind,
}

/// 解析エラーの原因
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ParseErrorKind {
    /// `=` がない
    #[error("missing '=' separator")]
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
    /// 値が長すぎる
    #[error("value is {length} bytes, exceeding the limit of {MAX_VALUE_LENGTH} bytes")]
    ValueTooLong {
        /// 値のバイト数
        length: usize,
    },
    /// 同じキーに、値と下位のキーの両方を設定しようとした
    #[error("key `{key}` is used both as a value and as a table")]
    KeyConflict {
        /// 衝突したキー
        key: String,
    },
}

/// ファイルの読み込みエラー
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LoadError {
    /// ファイルを読めない
    #[error("failed to read {path}")]
    Io {
        /// 読もうとしたファイル
        path: PathBuf,
        /// 原因
        #[source]
        source: std::io::Error,
    },
    /// ファイルの内容を解析できない
    #[error("failed to parse {path}")]
    Parse {
        /// 解析しようとしたファイル
        path: PathBuf,
        /// 原因
        #[source]
        source: ParseError,
    },
    /// スキーマファイルの内容を解析できない
    #[error("failed to parse schema {path}")]
    SchemaParse {
        /// 解析しようとしたスキーマファイル
        path: PathBuf,
        /// 原因
        #[source]
        source: SchemaParseError,
    },
    /// 設定ファイルがスキーマに従っていない
    #[error("{path} does not conform to the schema")]
    Validation {
        /// 検証した設定ファイル
        path: PathBuf,
        /// 違反の一覧
        #[source]
        source: ValidationErrors,
    },
}

impl ParseError {
    /// エラーが起きた行の番号（1始まり）を返す
    pub fn line(&self) -> usize {
        self.line
    }

    /// エラーの原因を返す
    pub fn kind(&self) -> &ParseErrorKind {
        &self.kind
    }
}

impl Config {
    /// 文字列を解析する
    ///
    /// # Errors
    ///
    /// 文法に合わない行がある場合に [`ParseError`] を返す。
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let mut config = Self::default();
        for (index, raw_line) in text.lines().enumerate() {
            let line = index + 1;
            let Some(entry) = parse_line(raw_line).map_err(|kind| ParseError { line, kind })?
            else {
                continue;
            };
            config
                .insert(&entry, line)
                .map_err(|kind| ParseError { line, kind })?;
        }
        Ok(config)
    }

    /// ファイルを読み込んで解析する
    ///
    /// # Errors
    ///
    /// ファイルを読めない場合は [`LoadError::Io`]、解析できない場合は [`LoadError::Parse`] を返す。
    pub fn load(path: impl AsRef<Path>) -> Result<Self, LoadError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|source| LoadError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&text).map_err(|source| LoadError::Parse {
            path: path.to_path_buf(),
            source,
        })
    }

    /// 設定ファイルを読み込み、スキーマファイルで検証する
    ///
    /// # Errors
    ///
    /// どちらかのファイルを読めない場合は [`LoadError::Io`]、設定ファイルを解析できない場合は
    /// [`LoadError::Parse`]、スキーマファイルを解析できない場合は [`LoadError::SchemaParse`]、
    /// スキーマに従っていない場合は違反をすべて集めた [`LoadError::Validation`] を返す。
    pub fn load_with_schema(
        path: impl AsRef<Path>,
        schema_path: impl AsRef<Path>,
    ) -> Result<Self, LoadError> {
        let path = path.as_ref();
        let schema = Schema::load(schema_path)?;
        let config = Self::load(path)?;
        schema
            .validate(&config)
            .map_err(|source| LoadError::Validation {
                path: path.to_path_buf(),
                source,
            })?;
        Ok(config)
    }

    /// `log.file` のような区切り付きのキーで、末端の値を取り出す
    ///
    /// キーが存在しない場合や、キーが表を指している場合は `None` を返す。
    pub fn get(&self, key: &str) -> Option<&str> {
        match self.get_value(key)? {
            Value::String(text) => Some(text),
            Value::Table(_) => None,
        }
    }

    /// 区切り付きのキーで、値または表を取り出す
    pub fn get_value(&self, key: &str) -> Option<&Value> {
        let mut segments = key.split(KEY_SEPARATOR);
        let mut value = self.root.get(segments.next()?)?;
        for segment in segments {
            let Value::Table(table) = value else {
                return None;
            };
            value = table.get(segment)?;
        }
        Some(value)
    }

    /// 最上位の表を返す
    pub fn root(&self) -> &Table {
        &self.root
    }

    /// 最上位の表を取り出す（所有権ごと受け取りたい場合に使う）
    pub fn into_root(self) -> Table {
        self.root
    }

    /// 1行分のキーと値を、区切りごとに入れ子の表へ格納する
    fn insert(&mut self, entry: &Entry<'_>, line: usize) -> Result<(), ParseErrorKind> {
        let (leaf, parents) = entry
            .segments
            .split_last()
            .ok_or(ParseErrorKind::EmptyKey)?;
        let mut table = &mut self.root;
        for (depth, segment) in parents.iter().enumerate() {
            let child = table
                .entry((*segment).to_owned())
                .or_insert_with(|| Value::Table(Table::new()));
            table = match child {
                Value::Table(child_table) => child_table,
                Value::String(_) => {
                    return Err(ParseErrorKind::KeyConflict {
                        key: entry.segments[..=depth].join("."),
                    });
                }
            };
        }
        match table.get(*leaf) {
            Some(Value::Table(_)) => {
                return Err(ParseErrorKind::KeyConflict {
                    key: entry.key.to_owned(),
                });
            }
            Some(Value::String(previous)) => {
                // sysctl は上から順に設定するため、後の行が有効になる
                tracing::warn!(
                    line,
                    key = entry.key,
                    previous,
                    "duplicate key overrides previous value"
                );
            }
            None => {}
        }
        table.insert((*leaf).to_owned(), Value::String(entry.value.to_owned()));
        Ok(())
    }
}

/// キーの階層の区切り文字
pub(crate) const KEY_SEPARATOR: char = '.';
/// 行頭に置くとコメントになる文字
pub(crate) const COMMENT_PREFIXES: [char; 2] = ['#', ';'];
/// 行頭に1つ置くと「設定の失敗を無視する」意味になる文字（格納する値には影響しない）
const IGNORE_FAILURE_PREFIX: char = '-';

/// 1行から取り出したキーと値
struct Entry<'a> {
    key: &'a str,
    segments: Vec<&'a str>,
    value: &'a str,
}

/// 1行を解析する。空行・コメント行は `None` を返す
fn parse_line(raw_line: &str) -> Result<Option<Entry<'_>>, ParseErrorKind> {
    let line = raw_line.trim();
    if line.is_empty() || line.starts_with(COMMENT_PREFIXES) {
        return Ok(None);
    }
    let line = line.strip_prefix(IGNORE_FAILURE_PREFIX).unwrap_or(line);
    let (key, value) = line
        .split_once('=')
        .ok_or(ParseErrorKind::MissingSeparator)?;
    let key = key.trim();
    let value = value.trim();
    if key.is_empty() {
        return Err(ParseErrorKind::EmptyKey);
    }
    let segments: Vec<&str> = key.split(KEY_SEPARATOR).collect();
    if segments.iter().any(|segment| segment.is_empty()) {
        return Err(ParseErrorKind::EmptyKeySegment {
            key: key.to_owned(),
        });
    }
    if value.len() > MAX_VALUE_LENGTH {
        return Err(ParseErrorKind::ValueTooLong {
            length: value.len(),
        });
    }
    Ok(Some(Entry {
        key,
        segments,
        value,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// 解析に失敗したときの行番号と原因を返す
    fn parse_error(text: &str) -> (usize, ParseErrorKind) {
        let error = Config::parse(text).unwrap_err();
        (error.line(), error.kind().clone())
    }

    #[test]
    fn ignores_blank_lines_and_comments() {
        let config = Config::parse("\n   \n# comment\n; comment\n  # indented\n").unwrap();

        assert!(config.root().is_empty());
    }

    #[test]
    fn trims_whitespace_around_key_and_value() {
        let config =
            Config::parse("  kernel.domainname\t=  example.com  \nnet.port=8080\n").unwrap();

        assert_eq!(config.get("kernel.domainname"), Some("example.com"));
        assert_eq!(config.get("net.port"), Some("8080"));
    }

    #[test]
    fn keeps_spaces_and_list_inside_value() {
        let config =
            Config::parse("kernel.modprobe = /sbin/mod probe\nports = 8080,9148\n").unwrap();

        assert_eq!(config.get("kernel.modprobe"), Some("/sbin/mod probe"));
        assert_eq!(config.get("ports"), Some("8080,9148"));
    }

    #[test]
    fn keeps_hash_in_middle_of_line_as_part_of_value() {
        let config = Config::parse("name = a # b\n").unwrap();

        assert_eq!(config.get("name"), Some("a # b"));
    }

    #[test]
    fn splits_only_at_first_equal_sign() {
        let config = Config::parse("query = a=b\n").unwrap();

        assert_eq!(config.get("query"), Some("a=b"));
    }

    #[test]
    fn strips_leading_dash_that_ignores_failures() {
        let config = Config::parse("-net.ipv4.ip_forward = 1\n").unwrap();

        assert_eq!(config.get("net.ipv4.ip_forward"), Some("1"));
    }

    #[test]
    fn accepts_empty_value() {
        let config = Config::parse("empty =\n").unwrap();

        assert_eq!(config.get("empty"), Some(""));
    }

    #[test]
    fn later_line_overrides_duplicate_key() {
        let config = Config::parse("debug = true\ndebug = false\n").unwrap();

        assert_eq!(config.get("debug"), Some("false"));
    }

    #[test]
    fn accepts_crlf_line_endings() {
        let config = Config::parse("a = 1\r\nb = 2\r\n").unwrap();

        assert_eq!(config.get("a"), Some("1"));
        assert_eq!(config.get("b"), Some("2"));
    }

    #[test]
    fn returns_error_when_separator_is_missing() {
        assert_eq!(
            parse_error("a = 1\nno separator\n"),
            (2, ParseErrorKind::MissingSeparator)
        );
    }

    #[test]
    fn returns_error_when_key_is_empty() {
        assert_eq!(parse_error(" = value\n"), (1, ParseErrorKind::EmptyKey));
        assert_eq!(parse_error("- = value\n"), (1, ParseErrorKind::EmptyKey));
    }

    #[test]
    fn returns_error_when_key_has_empty_segment() {
        for key in ["a..b", ".a", "a."] {
            assert_eq!(
                parse_error(&format!("{key} = 1\n")),
                (
                    1,
                    ParseErrorKind::EmptyKeySegment {
                        key: key.to_owned()
                    }
                ),
                "key: {key}"
            );
        }
    }

    #[test]
    fn accepts_value_at_length_limit_and_rejects_longer_value() {
        let at_limit = "x".repeat(MAX_VALUE_LENGTH);
        let over_limit = "x".repeat(MAX_VALUE_LENGTH + 1);

        assert!(Config::parse(&format!("a = {at_limit}\n")).is_ok());
        assert_eq!(
            parse_error(&format!("a = {over_limit}\n")),
            (
                1,
                ParseErrorKind::ValueTooLong {
                    length: MAX_VALUE_LENGTH + 1
                }
            )
        );
    }

    #[test]
    fn returns_error_when_value_is_then_used_as_table() {
        assert_eq!(
            parse_error("log = on\nlog.file = /var/log/a.log\n"),
            (
                2,
                ParseErrorKind::KeyConflict {
                    key: "log".to_owned()
                }
            )
        );
    }

    #[test]
    fn returns_error_when_table_is_then_used_as_value() {
        assert_eq!(
            parse_error("log.file = /var/log/a.log\nlog = on\n"),
            (
                2,
                ParseErrorKind::KeyConflict {
                    key: "log".to_owned()
                }
            )
        );
    }

    #[test]
    fn get_returns_none_for_missing_or_partial_key() {
        let config = Config::parse("log.file = a\n").unwrap();

        assert_eq!(config.get("missing"), None);
        assert_eq!(config.get("log.file.extra"), None);
        assert_eq!(config.get(""), None);
    }

    /// 1つの区切り（英小文字で始まる短い名前）
    const SEGMENT: &str = "[a-z][a-z0-9_-]{0,7}";

    proptest! {
        #[test]
        fn parsed_value_can_be_retrieved_by_its_key(
            segments in proptest::collection::vec(SEGMENT, 1..5),
            value in "[^\r\n]{0,64}",
        ) {
            let key = segments.join(".");

            let config = Config::parse(&format!("{key} = {value}\n")).unwrap();

            prop_assert_eq!(config.get(&key), Some(value.trim()));
        }

        #[test]
        fn never_panics_on_arbitrary_input(text in "\\PC*") {
            let _ = Config::parse(&text);
        }
    }
}
