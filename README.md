# nihongoka-source2-kit

Source 2 ゲームの翻訳作業を支援する CLI。Steam から原文を取得し、YAML で編集した翻訳を配布用の ZIP にまとめられる。

## インストール

Rust と Cargo を用意し、このリポジトリのルートで実行する。

```sh
cargo install --path . --locked
```

Steam からダウンロードする場合は、[DepotDownloader](https://github.com/SteamRE/DepotDownloader) も PATH に追加しておく。

## 使い方

翻訳対象のファイルと言語は、翻訳リポジトリの `.nihongoka.yaml` で指定する。以下はそのファイルがあるディレクトリで日本語版を作る例。

```sh
# 必要なゲームデータを ./steam にダウンロードし、対象ファイルを game/ に抽出
nihongoka-source2-kit fetch ./steam

# 原文を YAML に変換し、まだない翻訳ファイルを作成
nihongoka-source2-kit convert

# translate/ 内の日本語 YAML を編集したら、配布用 ZIP を作成
nihongoka-source2-kit build -l japanese -o japanese.zip
```

ゲームをインストール済みなら、`fetch --skip-download` に `game/` の親ディレクトリを指定すると、ダウンロードを省略できる。

ZIP のルートは `game/`。元が VPK 内のファイルは、言語別のフォルダに再パックされる（例: `game/dota_japanese/pak01_dir.vpk`）。未翻訳のキーは原文で補完しない。

## 既存の翻訳を JSON から移行する

```sh
nihongoka-source2-kit json-to-yaml japanese.json --base english.yaml -o japanese.yaml
```

`--base` を指定すると、原文 YAML のキー順で出力し、原文にないキーは警告して除外する。省略すると入力 JSON の順序を維持する。
