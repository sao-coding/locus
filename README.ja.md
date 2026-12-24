<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg">
    <img src=".github/assets/logo.svg" alt="Locus" width="360">
  </picture>
</p>

<p align="center"><b>Windows で軽快に動くデータベースクライアント。</b><br>GPU 描画、Rust 製、小さな exe 1 つ。</p>

<p align="center">
  <a href="../../releases"><img alt="Release" src="https://img.shields.io/github/v/release/sao-coding/locus?include_prereleases"></a>
  <a href="../../actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/sao-coding/locus/ci.yml?branch=main&label=CI"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4">
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-blue"></a>
</p>

<p align="center">
  <a href="../../releases/latest"><b>ダウンロード</b></a> ·
  <a href="#機能">機能</a> ·
  <a href="#faq">FAQ</a> ·
  <a href="README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/hero-dark.gif">
    <img src=".github/assets/screenshots/hero-light.gif" alt="30 万行をストリーミングで読み込み、Ctrl+2、Ctrl+3、Ctrl+1 で 3 つのスペースを切り替える" width="900">
  </picture>
  <br>
  <sub>30 万行がストリーミングで届き、<code>Ctrl+1…3</code> でスペースを切り替えます。スペースごとに接続、タブ、結果を別々に保持します。</sub>
</p>

- **固まりません。** クエリの実行中から、結果がグリッドにストリーミングされます。遅いクエリや巨大なテーブルでも、入力、スクロール、タブの切り替えは止まらず、キャンセルすればサーバー上のクエリも本当に停止します。
- **本番はデフォルトでロック。** Production とマークした接続は読み取り専用です。書き込みには時間制限付きのロック解除が必要で、書き込みを行う文は一つずつ確認され、すべて監査ログに残ります。
- **ウィンドウは 1 つ。** スペース、縦型タブ、分割ペイン。そのほかはコマンドパレットから。

## ダウンロード

最新のビルドは [Releases](../../releases/latest) から入手できます。Windows 版には 64 ビット版の Windows 10 または 11 が必要です。Linux 版は実験的で、Ubuntu 22.04 以降、または glibc 2.35 以降の 64 ビット環境が必要です。

| ファイル | |
|---|---|
| `locus-<version>-windows-x64-setup.exe` | インストーラー。ユーザー単位で管理者権限は不要。スタートメニューへの登録とアンインストーラー付き。 |
| `locus-<version>-windows-x64-portable.zip` | ポータブル版。好きな場所に展開して `locus.exe` を実行します。`sidecar.exe` は同じフォルダーに置いてください。 |
| `locus-<version>-windows-x64.exe` | 単一ファイル。インストール不要。初回使用時にヘルパーを展開するため、一部のウイルス対策ソフトが検出することがあります。その場合は別のビルドを選んでください。 |
| `locus-<version>-linux-x64.AppImage` | Linux、単一ファイル。実行権限を付けて（`chmod +x`）実行します。 |
| `locus-<version>-linux-x64.tar.gz` | Linux、アプリケーションメニューに登録されます。`tar -xzf locus-<version>-linux-x64.tar.gz -C ~/.local --strip-components=1` を実行し、一度ログインし直してください。 |

Windows 版にはコード署名がないため、初回は SmartScreen が警告を表示することがあります。Linux 版はパスワードをデスクトップのキーリング（GNOME Keyring、KWallet）に保存します。自動更新はなく、新しいバージョンがあることだけを知らせます。起動しない場合は `libxkbcommon-x11`（Debian、Ubuntu では `libxkbcommon-x11-0`）をインストールしてください。

<details>
<summary>ダウンロードしたファイルの検証</summary>

```powershell
# リリースページの .sha256 ファイルと比較
Get-FileHash .\locus-<version>-windows-x64.exe -Algorithm SHA256

# ビルドの来歴（GitHub CLI を使用）
gh attestation verify .\locus-<version>-windows-x64.exe --repo sao-coding/locus

# minisign 署名（公開鍵は minisign.pub にもあります）
minisign -Vm .\locus-<version>-windows-x64.exe -P RWRDNREpYa8EZ59rUGsAnTVNIMjNfUWhciyq6SgS2MpNZvMGj0yVAZ0s
```

</details>

## 対応データベース

| データベース | Locus の接続方法 |
|---|---|
| MySQL / MariaDB | 内蔵 (Rust) |
| PostgreSQL | 内蔵 (Rust) |
| SQLite | 内蔵 (Rust)。ファイルパスを指定して開く |
| Redis | 内蔵 (Rust)。キーブラウザーとコマンドウィンドウ付き |
| Oracle | 同梱のヘルパー。純 Go の [go-ora](https://github.com/sijms/go-ora) ドライバー |
| SQL Server | 同梱のヘルパー。純 Go の [go-mssqldb](https://github.com/microsoft/go-mssqldb) ドライバー |

追加のインストールは不要です。Oracle と SQL Server は、すべてのビルドに同梱されている `sidecar.exe` を経由します。

## 機能

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/spaces-dark.png">
        <img src=".github/assets/screenshots/spaces-light.png" alt="スペースのオプション：名前、色、アイコン">
      </picture>
      <p align="center"><b>スペース</b><br><sub>スペースごとに色とアイコンを設定</sub></p>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/prod-dark.png">
        <img src=".github/assets/screenshots/prod-light.png" alt="Production 接続は、ロックを解除するまで書き込みをブロックする">
      </picture>
      <p align="center"><b>本番ロック</b><br><sub>ロックを解除するまで書き込みをブロック</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/diagram-dark.png">
        <img src=".github/assets/screenshots/diagram-light.png" alt="外部キーから描いたスキーマのリレーション図">
      </picture>
      <p align="center"><b>リレーション図</b><br><sub>外部キーから描画。線をクリックすると JOIN を挿入</sub></p>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/palette-dark.png">
        <img src=".github/assets/screenshots/palette-light.png" alt="コマンド、タブ、テーブル、履歴を検索するコマンドパレット">
      </picture>
      <p align="center"><b>コマンドパレット</b><br><sub><code>Ctrl+K</code> でコマンド、タブ、テーブル、履歴を検索</sub></p>
    </td>
  </tr>
</table>

**ワークスペース**
- スペース：接続とタブをグループ化し、それぞれに色とアイコンを設定
- 縦型タブ。作業領域を最大 4 ペインに分割（`Ctrl+Shift+M` で 1 つを一時的に拡大）
- コマンドパレット、クエリ履歴、ライト / ダーク / システムのテーマ、English・简体中文・繁體中文・日本語

**クエリ**
- 構文ハイライト、検索 / 置換、整形、補完、外部キーに基づく JOIN 候補を備えた SQL エディター
- クエリパラメーター、保存したクエリとスニペット
- 自動コミットまたは手動トランザクション（コミット / ロールバック）
- 実行プラン

**結果**
- ストリーミングするグリッド、サーバー側でのキャンセル、絞り込み、選択範囲の統計
- 外部キーをたどって参照先の行へ移動
- セルをその場で編集。変更はトランザクション内で適用
- 値ビューアー：テキスト、JSON ツリー、16 進、画像

**オブジェクト**
- ページングとサーバー側検索に対応したオブジェクトツリー
- テーブル構造タブ、リレーション図
- ストアドプロシージャ、関数、トリガー、Oracle パッケージのソース表示とコンパイル

**接続とセキュリティ**
- SSH トンネル。パスワードは Windows 資格情報マネージャーに保存
- 本番保護：デフォルトで読み取り専用、時間制限付きのロック解除、監査ログ

**インポートとエクスポート**
- CSV と Excel のインポート
- CSV、xlsx、JSON、SQL INSERT、Markdown、HTML のエクスポート。サーバーから結果全体をストリーミングして出力することも可能

**AI ツール (MCP)**
- Claude Code、Cursor などのクライアント向けに、`127.0.0.1` 上で動く MCP サーバーを内蔵（デフォルトはオフ、トークン必須）。接続ごとにオフ / 読み取り専用 / 読み書きを設定でき、本番への書き込みは先に確認されます。詳しくは [docs/mcp.md](docs/mcp.md) を参照

**管理**
- サーバーアクティビティ：セッション、クエリの強制終了、サーバー変数
- Redis：キーブラウザー、型ごとの値ビューアー、コマンドウィンドウ

## パフォーマンス

<p align="center">
  <img src=".github/assets/compare-load.gif" alt="Locus（左）と DBeaver（右）で 100 万行を読み込む" width="900">
</p>

100 万行・12 列のテーブルを `SELECT *` で読み込んだ結果です。左が Locus、右が DBeaver 26.0.5。Locus は行が届いている途中から表示し、いつでもクエリを停止できます。GIF は実時間です。

| | Locus | DBeaver |
|---|---|---|
| 100 万行の読み込み時間 | 1.5〜1.7 秒（3 回） | 2.9 秒（1 回。2 回目はドライバーエラーで失敗） |
| アイドル時のメモリ | 約 100 MB | 約 340 MB |
| 読み込み直後のメモリ | 約 360 MB | 約 1.3 GB（ピーク 1.4 GB） |
| 結果を閉じた後のメモリ | 数秒で約 107 MB | 約 1.37 GB、解放されず |

Locus が常に速いわけではありません。10 万行の結果では、どちらも 1 秒以内に終わりました。

<details>
<summary>計測方法</summary>

Intel Core i5-14400F、RAM 15.8 GB、Windows 11、MariaDB 11.8.5 を同じマシン上で 127.0.0.1 経由・TLS なしで使用。Locus はリリースビルドで、タブごとの行数上限をオフにしています（設定にある別の 100 万行のメモリ上限は有効で、このテーブルはちょうどその行数です）。DBeaver はデフォルトの 1 GB ヒープで、フェッチサイズを既定の 200 から 1,000,000 に上げ、一度にすべて読み込ませました。メモリはプロセスのプライベートメモリを約 1 秒ごとにサンプリングしたものです。2 つのプログラムは別々のセッションで計測し、DBeaver は 1 回だけなので、DBeaver の列はベンチマークではなく 1 回の観測として読んでください。

</details>

## キーボード

| キー | 操作 |
|---|---|
| `Ctrl+K` / `Ctrl+Shift+P` | コマンドパレット |
| `Ctrl+Enter` / `Ctrl+Shift+Enter` | すべて（`F5` も可） / カーソル位置の文だけを実行（選択範囲があればその部分） |
| `Ctrl+E` | カーソル位置の文を Explain |
| `Ctrl+S` | クエリを保存 |
| `Ctrl+T` / `Ctrl+W` | 新しいタブ / タブを閉じる |
| `Ctrl+\` / `Ctrl+Shift+\` | 右に分割 / 下に分割 |
| `Ctrl+Shift+M` | 現在のペインを拡大 |
| `Ctrl+1…9` | スペースを切り替え |
| `Ctrl+Shift+O` | スペースを検索。`Enter` で直前のスペースに戻る |
| `Ctrl+B` / `Ctrl+J` | サイドバー / 右パネル |
| `Ctrl+Shift+E` | 結果をエクスポート |
| `Ctrl+,` | 設定 |

すべてのショートカットは「設定 › ショートカット」で確認・変更できます。変更した内容は `%APPDATA%\Locus\keymap.json` に保存されます。詳しくは [docs/keymap.md](docs/keymap.md) を参照してください。

## FAQ

**Production 接続でも、`SELECT` でデータが変わることはありますか？** ガードは文のテキストを読んで判断するため、`SELECT` から呼び出される関数が実際に何をするかまでは分かりません。副作用があると分かっている組み込み関数（`nextval`、`pg_terminate_backend`、`GET_LOCK` など）は書き込みとして扱われますが、ユーザー自身が作った関数は対象外です。

**アップデートはどう動きますか？** Locus は 1 日に 1 回ほど GitHub に新しいリリースがあるか問い合わせ、あればステータスバーに表示します。新しいバージョンはバックグラウンドでダウンロードされ、「再起動して更新」を選び、かつ minisign 署名が `minisign.pub` と一致した場合にのみインストールされます。それぞれのコピーは、インストールしたときと同じ方法で更新されます。インストーラー版は新しいセットアップを実行し、zip のポータブル版は `locus.exe` と `sidecar.exe` を入れ替え、単一 exe 版は自身を置き換えます。Scoop でインストールした場合は `scoop update` に任せます。どちらも「設定 › バージョンと更新」でオフにできます。

**設定やデータをリセット・完全に削除するには？** ポータブル版は `data` フォルダーを削除してください。それ以外の場合、設定、接続、履歴は `%APPDATA%\Locus` にあります。`%LOCALAPPDATA%\Locus` にはダウンロードしたアップデートと、単一 exe 版が展開したヘルパーがあります。両方のフォルダーを削除してください。

**すべてのデータをプログラムの隣に置けますか？** はい、それがポータブルモードです。zip 版には `locus.exe` の隣に `data` フォルダーが付属していて、それがある間、Locus が書き込むものすべて（設定、接続、履歴、ログ、ダウンロードしたアップデート）は AppData ではなくそこに保存されます。アップデートしても `data` フォルダーには手を触れません。単一 exe 版をポータブルにするには、その隣に空の `data` フォルダーを作成してください。インストーラー版と Scoop 版は常に AppData を使います。

- 保存したパスワードはファイルに書き込まれません。保存したコンピューターの Windows 資格情報マネージャーに残るため、ポータブルフォルダーを別のコンピューターにコピーすると、再入力が求められます。
- `data` フォルダーは書き込み可能である必要があります。書き込めない場合（たとえば Program Files の下）、Locus は起動時にその旨を知らせ、フォルダーを移動するまで AppData を使います。
- Locus は既存のデータを自動ではコピーしません。持ち込むには、Locus を終了し、`%APPDATA%\Locus` の中身を `data` にコピーしてください。詳しくは [docs/configuration.md](docs/configuration.md) を参照してください。

**パスワードはどこかに送信されますか？** いいえ。[プライバシー](#プライバシー)を参照してください。

## プライバシー

Locus にはテレメトリもアカウントもありません。設定したデータベース、SSH ホスト、Git リモートを除くと、唯一のネットワークリクエストは GitHub への 1 日 1 回のアップデート確認で、送るのは `User-Agent: Locus/<version>` だけです。これはオフにできます。オプションの MCP サーバー（デフォルトはオフ）は 127.0.0.1 のみで待ち受けます。パスワードは Windows 資格情報マネージャーに保存され、ファイルには書き込まれません。クエリ履歴と監査ログはお使いのマシンの `%APPDATA%\Locus` に残り、結果のデータがそこに書き込まれることはありません。

## コントリビュート

バグ報告とプルリクエストを歓迎します。[issue](../../issues/new/choose) を開くときは、接続しているデータベースとそのバージョン、実行した操作を書いてください。パスワードや接続文字列は絶対に貼らないでください。セキュリティ上の問題は、公開の issue ではなく [SECURITY.md](SECURITY.md) を参照してください。

### ソースからのビルド

Windows または Linux（必要なパッケージは [CONTRIBUTING.md](CONTRIBUTING.md#linux) を参照）、最近の stable 版 Rust、Go（Oracle / SQL Server 用ヘルパーのため）が必要です。

```powershell
.\sidecar\build.ps1                # sidecar\bin\sidecar.exe
cargo build --release -p app       # target\release\locus.exe（sidecar\bin\sidecar.exe を使用）
cargo build --release -p app --features embed-sidecar   # 単一ファイル版 exe、sidecar を内蔵
cargo test --workspace --lib --bins
```

`Cargo.lock` を再生成しないでください。`gpui-kit` はスナップショットで、依存関係を再解決するとビルドが壊れます。詳しくは [CONTRIBUTING.md](CONTRIBUTING.md) を、設定ファイルと環境変数は [docs/configuration.md](docs/configuration.md) を、ソースコードの地図は [docs/README.md](docs/README.md) を参照してください。

## 謝辞

- [GPUI](https://www.gpui.rs/) と `gpui-kit`：UI
- [Arc](https://arc.net)：スペースと縦型タブの着想

[LinuxDo](https://linux.do/) コミュニティのご支援に感謝いたします。

同梱しているすべてのコンポーネントのライセンスは [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) にあります。

## ライセンス

[AGPL-3.0](LICENSE)
