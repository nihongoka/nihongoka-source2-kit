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

`convert` は対象言語の公式訳が `game/` にあれば、言語名に `_official` を付けて毎回書き出す（例: `translate/main/dota_japanese_official.yaml`）。手動翻訳用の `dota_japanese.yaml` は存在しないときだけ空で作成する。配布用 ZIP には手動翻訳だけを使う。

ゲームをインストール済みなら、`fetch --skip-download` に `game/` の親ディレクトリを指定すると、ダウンロードを省略できる。

ZIP のルートは `game/`。元が VPK 内のファイルは、言語別のフォルダに再パックされる（例: `game/dota_japanese/pak01_dir.vpk`）。未翻訳のキーは原文で補完しない。

## 既存の翻訳を JSON から移行する

```sh
nihongoka-source2-kit json-to-yaml japanese.json --base english.yaml -o japanese.yaml
```

`--base` を指定すると、原文 YAML のキー順で出力し、原文にないキーは警告して除外する。省略すると入力 JSON の順序を維持する。

## 翻訳キーの差分を確認する

```sh
# 直前のコミットからの原文の変更
nihongoka-source2-kit diff --base HEAD^

# 前回の配布コミットからの日本語訳の変更を JSON で取得
nihongoka-source2-kit diff --base "$DOTA2_LAST_RELEASE_SHA" --language japanese --json
```

各コミットの `.nihongoka.yaml` にあるファイルを対象に、キーの追加（A）・値の変更（M）・削除（R）をファイル別と合計で表示する。キーの並べ替えや値が同じ書式変更は数えない。

比較先は既定で `HEAD`。別のコミットを指定するには `--head` を使う。未コミットの変更は含まない。初回配布などで `--base` を省略すると、全キーを追加として集計する。

`.nihongoka.yaml` で `translate: {path: main/dota_$LANG$.yaml, draft: true}` と指定すると、`build` はそのファイルを配布用 ZIP とその中の VPK から除外する。`draft` の既定値は `false`。
