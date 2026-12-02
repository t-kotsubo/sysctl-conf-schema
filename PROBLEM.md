# 問題文



## linuxのsysctl.confと同じ文法の任意のファイルをロードし、辞書型・Map等に格納するプログラムを作成してください。

- sysctl.confの文法についてはこちらをご確認ください

https://man7.org/linux/man-pages/man5/sysctl.conf.5.html

- プログラムはライブラリとしてファイルをParseするのに利用する想定と考えてください。任意のファイルをロードし、変数に格納できるようにしたいです。
- 担当者から指定がなければ、Go / Scala / Rust / C# のいずれかで実装してください

## 入力例１

```
endpoint = localhost:3000
debug = true
log.file = /var/log/console.log
```

## 入力例２

```
endpoint = localhost:3000
# debug = true
log.file = /var/log/console.log
log.name = default.log
```

## 格納した変数の中身の期待値

(※) わかりやすさのために出力例をJson形式で書いていますが、Json形式で出力する必要はありません。

## 入力例１の出力例

```json
{
  "endpoint": "localhost:3000",
  "debug": "true",
  "log": {
    "file": "/var/log/console.log"
  }
}
```

## 入力例2の出力例

```json
{
  "endpoint": "localhost:3000",
  "log": {
    "file": "/var/log/console.log",
    "name": "default.log",
  }
}
```

