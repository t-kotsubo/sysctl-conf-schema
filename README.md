# sysctl-conf

Linux の `sysctl.conf` と同じ文法のファイルを読み込み、キーの `.` 区切りごとに入れ子にした Map（`BTreeMap`）に格納する Rust のライブラリです。課題の内容は [PROBLEM.md](PROBLEM.md) にあります。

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
| `LoadError` | ファイルを読めない（`Io`）と、解析できない（`Parse`）を分け、どちらもパスと元のエラーを保持する |

- Map には `BTreeMap` を使い、キーの順序を決定的にしている（表示やテストの比較が安定する）
- ライブラリはログの出力先を決めず、`tracing` のイベントだけを発行する（出力の設定はアプリケーション側で行う）
- `unsafe` は使わない（`unsafe_code = "forbid"`）。本番コードでは `unwrap` を使わない

### 計算量

入力の文字数を `N`、行数を `L`、キーの階層の深さを `D`、表の要素数を `M` とすると、解析は `O(N + L · D · log M)` 時間、`O(N)` 空間です。取り出し（`get`）は `O(D · log M)` です。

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
| `src/lib.rs` のプロパティベーステスト | 任意のキーと値を1行書くと `get` で同じ値を取り出せること、任意の入力で panic しないこと（`proptest`） |

CI（GitHub Actions）では、push と PR のたびに上記の検査とドキュメントの生成を行います。
