# sysctl-conf

Linux の `sysctl.conf` と同じ文法のファイルを読み込み、キーの `.` 区切りごとに入れ子にした Map（`BTreeMap`）に格納する Rust のライブラリです。スキーマファイルで、入力値に不備がないかを検証することもできます。

- 課題1（解析と格納）: [PROBLEM.md](PROBLEM.md)
- 課題2（スキーマによる検証）: [PROBLEM2.md](PROBLEM2.md)

---

## 使い方

```rust
use sysctl_conf::{Config, Value};

let config = Config::load("/etc/sysctl.conf")?;           // ファイルから読み込む
let config = Config::parse("log.file = /var/log/a.log")?; // 文字列から解析する

// 区切り付きのキーで値を取り出す
assert_eq!(config.get("log.file"), Some("/var/log/a.log"));

// 入れ子の Map をそのまま使う
if let Some(Value::Table(log)) = config.root().get("log") {
    assert!(log.contains_key("file"));
}
```

入力例1を読み込んだ結果は、次の構造になります（`Value::String` が末端の値、`Value::Table` が下位のキーを持つ表です）。

```text
{
  "debug":    String("true"),
  "endpoint": String("localhost:3000"),
  "log":      Table({ "file": String("/var/log/console.log") }),
}
```

動作確認用の example で、任意のファイルの格納結果を表示できます。

```bash
cargo run --example dump -- tests/fixtures/example1.conf
```

---

## スキーマによる検証

### スキーマファイルの形式

1行に `キー -> 型` を1つ書きます。キーは設定ファイルと同じ `.` 区切りです。空行と、`#` または `;` で始まる行は無視します（設定ファイルと同じ）。

```text
# tests/fixtures/example.schema
endpoint -> string
debug    -> bool
log.file -> string
retry    -> integer
```

| 型 | 認める値 |
|---|---|
| `string` | 任意の文字列 |
| `bool` | `true` または `false` |
| `integer` | 符号付き64ビットの10進整数（`-3`・`42` など） |

### 使い方

```rust
use sysctl_conf::{Config, Schema};

// 設定ファイルとスキーマファイルを一緒に読み込み、検証する
let config = Config::load_with_schema("app.conf", "app.schema")?;

// 読み込み済みの設定を、別に読み込んだスキーマで検証することもできる
let schema = Schema::load("app.schema")?;
schema.validate(&config)?;
```

違反は、最初の1件で止めずにすべて集めて返します（`LoadError::Validation`）。`examples/dump` で `--schema` を指定すると、違反の一覧を表示して終了コード 1 で終わります。

```console
$ cargo run --example dump -- tests/fixtures/invalid.conf --schema tests/fixtures/example.schema
Error: tests/fixtures/invalid.conf does not conform to the schema

Caused by:
    found 3 violation(s):
      - debug: expected bool, found "yes"
      - lgo.file: key is not defined in the schema
      - retry: expected integer, found "three"
```

### 検証の規則

| 状況 | 扱い | 理由 |
|---|---|---|
| スキーマにあるキーが、設定にない | 違反（必須） | 「スキーマに従っていない」状態に当たる |
| 設定にあるキーが、スキーマにない | 違反 | `lgo.file` のような打ち間違いを検出するのが、検証の主な目的のため |
| `bool` に `true`・`false` 以外 | 違反 | 課題の例に合わせる。`1`・`yes` などを認めると、解釈が利用側で分かれる |
| `integer` に範囲外の値や `1.0` | 違反 | 64ビット整数として扱えない値を通さない |
| 値を期待したキーが表になっている（`log -> string` なのに `log.file` がある） | 違反 | 構造の違いも、スキーマとの不一致として扱う |
| スキーマ自体の誤り（`->` がない、未知の型、キーの重複、`log` と `log.file` の両方を定義） | 行番号付きのエラー | スキーマの誤りを、設定の違反と区別して直せるようにする |

---

## 仕様の解釈

[sysctl.conf(5)](https://man7.org/linux/man-pages/man5/sysctl.conf.5.html) に従います。

- 1行に `token = value` を1つ書く。`=` の前後の空白はあってもなくてもよく、キーと値の前後の空白は取り除く
- 値に引用符は不要で、途中の空白はそのまま残す（例: `kernel.modprobe = /sbin/mod probe`）
- 空行と、`#` または `;` で始まる行は無視する
- 値はすべて文字列として格納する（課題の期待値も `"debug": "true"` と文字列のため）

man ページに定めがない、または解釈が分かれる点は、次のように扱います。

| 入力 | 扱い | 理由 |
|---|---|---|
| 同じキーが2回出る | 後の行で上書きし、`tracing` で警告を出す | sysctl は上から順に設定するため、後の行が有効になる |
| `a = 1` と `a.b = 2` の両方がある | 行番号付きのエラー | 入れ子の Map では両方を表せない。どちらかを黙って捨てると設定が失われる |
| 行頭の `-`（設定の失敗を無視する印） | 取り除いてキーとして扱う | 格納する値には影響しないため |
| `=` がない行、空のキー、`a..b` のような空の区切り | 行番号付きのエラー | 不正な行を黙って無視しない |
| 値が空（`key =`） | 空文字列として格納する | 文法上は有効 |
| 値が 4096 バイトを超える | エラー | man ページの BUGS に /proc の上限として記載がある |
| 行の途中の `#`（`a = x # y`） | 値の一部とする | コメントは行頭だけと定められている |
| キーの区切りの `/` | 区切りとして扱わない | sysctl.conf(5) の記述は `.` だけ |

---

## 設計

| 型・関数 | 役割 |
|---|---|
| `Config::parse(&str)` | 文字列を解析する。ファイル I/O から切り離し、テストしやすくしている |
| `Config::load(path)` | ファイルを読み込み、`parse` を呼ぶ |
| `Config::get("a.b")` | 区切り付きのキーで末端の値を取り出す（キーが表を指す場合は `None`） |
| `Config::root()`・`into_root()` | 入れ子の Map（`BTreeMap<String, Value>`）を参照・取得する |
| `Value` | `String`（末端の値）と `Table`（下位の表）の enum。値と表を同時に持つ不正な状態を、型で表せないようにしている |
| `ParseError` | 行番号（`line()`）と原因（`kind()`）を持つ。原因は enum なので、呼び出し側で分岐できる |
| `LoadError` | ファイルを読めない（`Io`）、解析できない（`Parse`）、スキーマを解析できない（`SchemaParse`）、スキーマに従っていない（`Validation`）を分け、どれもパスと元のエラーを保持する |
| `Schema::parse`・`load`・`validate` | スキーマを解析・読み込みし、設定を検証する |
| `Config::load_with_schema(path, schema_path)` | 設定とスキーマを一緒に読み込み、検証まで行う |
| `ValidationErrors` | 違反（キーと種類）の一覧。キーの順に並ぶ |

- Map には `BTreeMap` を使い、キーの順序を決定的にしている（表示やテストの比較が安定する）
- ライブラリはログの出力先を決めず、`tracing` のイベントだけを発行する（出力の設定はアプリケーション側で行う）
- `unsafe` は使わない（`unsafe_code = "forbid"`）。本番コードでは `unwrap` を使わない
- 課題2の機能は、課題1の公開 API を変えずに追加している（`LoadError` は `#[non_exhaustive]` のため、変種の追加は互換性を壊さない）

### 計算量

入力の文字数を `N`、行数を `L`、キーの階層の深さを `D`、表の要素数を `M` とすると、解析は `O(N + L · D · log M)` 時間、`O(N)` 空間です。取り出し（`get`）は `O(D · log M)` です。

スキーマのキーの数を `S` とすると、スキーマの解析は `O(S · D · log S)`、検証は設定の末端の値の数を `K` として `O((S + K) · D · log M)` です（違反の並べ替えを除く）。

---

## 開発

必要なもの: rustup（`rust-toolchain.toml` で Rust 1.100 に固定。未導入のバージョンは rustup が自動で入れます）

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

| テスト | 内容 |
|---|---|
| `tests/examples.rs` | 課題の入力例1・2をファイルから読み込み、期待値の Map と一致することを確かめる。ファイルがない・解析できない場合のエラーも確かめる |
| `src/lib.rs` の単体テスト | 上記「仕様の解釈」の各項目（境界値・異常系を含む） |
| `tests/schema.rs` | スキーマファイルと設定ファイルを一緒に読み込み、正常・違反の一覧・スキーマの誤り・ファイルがない場合を確かめる |
| `src/schema.rs` の単体テスト | 上記「検証の規則」の各項目と、スキーマの文法の誤り |
| `src/lib.rs` のプロパティベーステスト | 任意のキーと値を1行書くと `get` で同じ値を取り出せること、任意の入力で panic しないこと（`proptest`） |

CI（GitHub Actions）では、push と PR のたびに上記の検査とドキュメントの生成を行います。
