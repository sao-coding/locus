<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg">
  <img src=".github/assets/logo.svg" alt="Locus" width="320">
</picture>

<h3>高負荷でも滑らかに動作する GPU レンダリング・データベースクライアント。</h3>

<p>
  Rust 製 · ストリーミング結果表示 · 本番環境はデフォルトで読み取り専用 · 軽量な単一実行ファイル
</p>

<p>
  <a href="../../releases"><img alt="Release" src="https://img.shields.io/github/v/release/sao-coding/locus?include_prereleases&style=flat-square&color=F8661A"></a>
  <a href="../../actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/sao-coding/locus/ci.yml?branch=main&label=CI&style=flat-square"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square">
  <img alt="Linux Experimental" src="https://img.shields.io/badge/Linux-Experimental-555555?style=flat-square">
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/License-AGPL--3.0-blue?style=flat-square"></a>
</p>

<p>
  <a href="../../releases/latest"><b>ダウンロード</b></a> ·
  <a href="#主な機能">主な機能</a> ·
  <a href="#対応データベース">対応データベース</a> ·
  <a href="#パフォーマンス">パフォーマンス</a> ·
  <a href="#キーボードショートカット">ショートカット</a> ·
  <a href="#faq">FAQ</a>
</p>

<p>
  <sub>
    <a href="README.md">English</a> ·
    <a href="README.zh-TW.md">繁體中文</a> ·
    <a href="README.zh-CN.md">简体中文</a> ·
    <b>日本語</b>
  </sub>
</p>

<br>

<img src=".github/assets/redesign/hero-split.png" alt="Locus — ライトモードとダークモードの GPU レンダリング・ワークスペース" width="100%">

<br>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>フリーズしない操作感</b><br>
      <sub>クエリ実行中も結果がリアルタイムにグリッドへストリーミングされます。入力・スクロール・タブ切替も滑らかで、<b>キャンセル</b>はサーバー側のクエリを確実に停止します。</sub>
    </td>
    <td width="33%" valign="top">
      <b>本番環境ロック</b><br>
      <sub>Production 接続はデフォルトで読み取り専用。書き込みには時限アンロックとステートメントごとの確認が必要で、すべてローカル監査ログに記録されます。</sub>
    </td>
    <td width="33%" valign="top">
      <b>集中できる単一ウィンドウ</b><br>
      <sub>独立した Space、縦型タブ、4 分割ペイン、<code>Ctrl+K</code> コマンドパレットにより、すべての接続と結果へ素早くアクセスできます。</sub>
    </td>
  </tr>
</table>

</div>

---

## 動作デモ

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/hero-dark.gif">
    <img src=".github/assets/screenshots/hero-light.gif" alt="30 万行をストリーミング取得し、Ctrl+2・Ctrl+3・Ctrl+1 で 3 つの Space を切り替える様子" width="900">
  </picture>
  <br>
  <sub><b>実機キャプチャ：</b>UI をブロックせずに 300,000 行をストリーミング表示し、<code>Ctrl+1…3</code> で独立した Space を瞬時に切り替え。</sub>
</div>

---

## 主な機能

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/spaces-dark.png">
        <img src=".github/assets/screenshots/spaces-light.png" alt="Space 設定：名前、カラー、アイコン" width="100%">
      </picture>
      <br><br>
      <b>Spaces と縦型タブ</b><br>
      <sub>接続・タブ・結果をプロジェクトや環境ごとの独立した Space に整理でき、個別のカラーとアイコンを設定できます。最大 4 ペイン分割と <code>Ctrl+Shift+M</code> によるペイン最大化にも対応。</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/prod-dark.png">
        <img src=".github/assets/screenshots/prod-light.png" alt="アンロックするまで書き込みをブロックする Production 接続" width="100%">
      </picture>
      <br><br>
      <b>本番環境ロック（Production Lock）</b><br>
      <sub>重要な接続を Production に設定して誤書き込みを防止。必要な時だけ一時的にアンロックし、書き込みステートメントごとに確認した上でローカル監査ログを残します。</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/diagram-dark.png">
        <img src=".github/assets/screenshots/diagram-light.png" alt="外部キーから自動生成されるインタラクティブなリレーション図" width="100%">
      </picture>
      <br><br>
      <b>リレーション図（Relationship Diagram）</b><br>
      <sub>外部キーからスキーマのリレーション図を自動生成。リレーション線をクリックするだけで、正確な <code>JOIN</code> 句をアクティブなクエリへ挿入できます。</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/palette-dark.png">
        <img src=".github/assets/screenshots/palette-light.png" alt="コマンド、タブ、テーブル、履歴を検索できるコマンドパレット" width="100%">
      </picture>
      <br><br>
      <b>コマンドパレット（Command Palette）</b><br>
      <sub><code>Ctrl+K</code> を押すだけでコマンド、開いているタブ、テーブル、Space、クエリ履歴へキーボードから手を離さずにジャンプできます。</sub>
    </td>
  </tr>
</table>

### 充実の標準機能

<table>
  <tr>
    <td width="50%" valign="top">
      <b>SQL とクエリ編集</b>
      <ul>
        <li>シンタックスハイライト、検索・置換、SQL フォーマット、スマート補完</li>
        <li>外部キーを認識した <code>JOIN</code> 候補の提案</li>
        <li>クエリパラメータ、保存済みクエリ、再利用可能なスニペット</li>
        <li>自動コミット／手動トランザクション（Commit / Rollback）と実行計画表示</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <b>ストリーミング結果グリッド</b>
      <ul>
        <li>サーバー側キャンセル、フィルタ、選択範囲の統計に対応したリアルタイムグリッド</li>
        <li>インライン外部キープレビュー：外部キーセル横のリレーションボタンをクリックするだけで参照先の行をポップアップ表示（追加クエリ不要）</li>
        <li>トランザクション内で安全に適用されるインラインセル編集</li>
        <li>リッチ値ビューア：テキスト、JSON ツリー、Hex、画像プレビュー</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <b>スキーマと管理機能</b>
      <ul>
        <li>サーバー側検索対応のページング付きオブジェクトツリー＆テーブル構造エディタ</li>
        <li>ストアドプロシージャ、関数、トリガー、Oracle パッケージのソース表示・コンパイル</li>
        <li>サーバーアクティビティ監視：アクティブセッション、クエリ強制終了、サーバー変数</li>
        <li>内蔵 Redis キーブラウザ、型別値ビューア、コマンドウィンドウ</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <b>インポート・エクスポートと AI（MCP）</b>
      <ul>
        <li>CSV / Excel インポート、CSV・xlsx・JSON・SQL <code>INSERT</code>・Markdown・HTML エクスポート（サーバーからの完全ストリーミング出力対応）</li>
        <li>SSH トンネル＆ OS 資格情報ストア（Windows 資格情報マネージャー / Linux キーリング）</li>
        <li>ローカル MCP サーバー内蔵（<code>127.0.0.1</code> 限定・デフォルト無効・トークン認証）。Claude Code や Cursor などの AI クライアントから接続ごとのアクセス制御付きで利用可能 — 詳細は <a href="docs/mcp.md">docs/mcp.md</a></li>
      </ul>
    </td>
  </tr>
</table>

---

## 対応データベース

追加のドライバインストールは不要です。ネイティブエンジンは Rust で直接動作し、Oracle と SQL Server は各ビルドに同梱の `sidecar.exe` 経由で接続します。

| データベース | ドライバ | 主な対応機能 |
|---|---|---|
| **MySQL / MariaDB** | 内蔵（Rust） | ストリーミンググリッド、セッション、変数、ルーチン |
| **PostgreSQL** | 内蔵（Rust） | ストリーミンググリッド、スキーマ、実行計画、トランザクション |
| **SQLite** | 内蔵（Rust） | ローカルファイル直接接続、高速インライン編集 |
| **Redis** | 内蔵（Rust） | キーブラウザ、型別値ビューア、コマンドウィンドウ |
| **Oracle** | 同梱 Pure-Go（[go-ora](https://github.com/sijms/go-ora)） | パッケージ、プロシージャ、トリガー（Instant Client 不要） |
| **SQL Server** | 同梱 Pure-Go（[go-mssqldb](https://github.com/microsoft/go-mssqldb)） | ネイティブ TDS 対応、レガシー証明書オプション |

---

## パフォーマンス

<div align="center">
  <img src=".github/assets/compare-load.gif" alt="Locus（左）と DBeaver（右）による 1,000,000 行読み込み比較" width="900">
  <br>
  <sub><b>リアルタイム比較：</b>1,000,000 行・12 カラムのテーブルに対する <code>SELECT *</code> — Locus（左） vs. DBeaver 26.0.5（右）。</sub>
</div>

<br>

| 指標 | Locus | DBeaver 26.0.5 |
|---|---|---|
| **読み込み時間（1,000,000 行）** | **1.5 – 1.7 秒**（3 回計測） | 2.9 秒（1 回計測；2 回目はドライバエラー） |
| **アイドル時メモリ** | **約 100 MB** | 約 340 MB |
| **読み込み直後のメモリ** | **約 360 MB** | 約 1.3 GB（ピーク 1.4 GB） |
| **タブを閉じた後のメモリ** | **約 107 MB**（数秒で解放） | 約 1.37 GB（解放されず） |

> 少量データでは必ずしも Locus が速いとは限りません（100,000 行ではどちらも 1 秒未満で完了します）。

<details>
<summary>計測環境と条件</summary>

Intel Core i5-14400F、15.8 GB RAM、Windows 11、ローカルホスト（`127.0.0.1`）上の MariaDB 11.8.5、TLS なし。Locus はリリースビルドでタブごとの行数上限をオフに設定（設定の 1,000,000 行メモリ上限は有効；対象テーブルはちょうど 1,000,000 行）。DBeaver はデフォルトの 1 GB ヒープのまま、一括読み込みのため fetch size を 1,000,000（デフォルト 200）に変更。別セッションで Private Memory を約 1 回/秒サンプリングしました。DBeaver は 1 回のみの計測であるため、正式なベンチマークではなく単一の観測値としてご参照ください。

</details>

---

## ダウンロード

最新ビルドは [**GitHub Releases**](../../releases/latest) から入手できます。
Windows 版は **Windows 10 / 11（64-bit）**、実験的 Linux 版は **Ubuntu 22.04+**（または glibc 2.35+ の 64-bit ディストリビューション）が必要です。

| パッケージ | プラットフォーム | 説明 |
|---|---|---|
| `locus-<version>-windows-x64-setup.exe` | Windows | ユーザー単位インストーラー（管理者権限不要）。スタートメニュー登録・アンインストーラー付き。 |
| `locus-<version>-windows-x64-portable.zip` | Windows | ポータブル版アーカイブ。任意のフォルダへ展開し、`sidecar.exe` と同階層の `locus.exe` を実行。 |
| `locus-<version>-windows-x64.exe` | Windows | 単一実行ファイル。初回起動時のヘルパー展開で一部セキュリティソフトが誤検知する場合があります。その場合はインストーラーまたは zip 版をご利用ください。 |
| `locus-<version>-linux-x64.AppImage` | Linux | 単一 AppImage ファイル（`chmod +x` して実行）。 |
| `locus-<version>-linux-x64.tar.gz` | Linux | メニュー登録付きアーカイブ：`tar -xzf locus-<version>-linux-x64.tar.gz -C ~/.local --strip-components=1` 実行後、一度再ログイン。 |

> **注意：** Windows バイナリはコード署名されていないため、初回起動時に SmartScreen の警告が表示される場合があります。Linux 版ではパスワードはデスクトップキーリング（GNOME Keyring / KWallet）に保存されます。起動できない場合は `libxkbcommon-x11`（Debian/Ubuntu は `libxkbcommon-x11-0`）をインストールしてください。

<details>
<summary>ダウンロードの検証（SHA256 / GitHub Attestation / minisign）</summary>

```powershell
# リリースページの .sha256 ファイルと照合
Get-FileHash .\locus-<version>-windows-x64.exe -Algorithm SHA256

# GitHub CLI でビルド来歴を検証
gh attestation verify .\locus-<version>-windows-x64.exe --repo sao-coding/locus

# minisign 署名を検証（公開鍵は minisign.pub にも収録）
minisign -Vm .\locus-<version>-windows-x64.exe -P RWRDNREpYa8EZ59rUGsAnTVNIMjNfUWhciyq6SgS2MpNZvMGj0yVAZ0s
```

</details>

---

## キーボードショートカット

| ショートカット | 操作 |
|---|---|
| `Ctrl+K` / `Ctrl+Shift+P` | コマンドパレットを開く |
| `Ctrl+Enter` / `F5` | すべてのステートメントを実行 |
| `Ctrl+Shift+Enter` | カーソル位置のステートメント（または選択範囲）を実行 |
| `Ctrl+E` | カーソル位置のステートメントの実行計画を表示 |
| `Ctrl+S` | クエリを保存 |
| `Ctrl+T` / `Ctrl+W` | 新しいタブ／タブを閉じる |
| `Ctrl+\` / `Ctrl+Shift+\` | 右に分割／下に分割 |
| `Ctrl+Shift+M` | 現在のペインを最大化 |
| `Ctrl+1…9` | Space を切り替え |
| `Ctrl+Shift+O` | Space を検索（`Enter` で直前の Space へ戻る） |
| `Ctrl+B` / `Ctrl+J` | サイドバー／右パネルの表示切替 |
| `Ctrl+Shift+E` | 結果をエクスポート |
| `Ctrl+,` | 設定を開く |

すべてのキーバインドは **設定 › ショートカット** でカスタマイズできます（`%APPDATA%\Locus\keymap.json` に保存；詳細は [docs/keymap.md](docs/keymap.md)）。

---

## プライバシー

Locus は **テレメトリなし**・**アカウント不要**です。

- ユーザーが設定したデータベース・SSH ホスト・Git リモート以外の通信は、無効化可能な 1 日 1 回の GitHub 更新確認のみです（`User-Agent: Locus/<version>` のみ送信）。
- 内蔵 MCP サーバーはデフォルトで無効であり、`127.0.0.1` のみにバインドされます。
- パスワードは Windows 資格情報マネージャー（または Linux キーリング）に保存され、平文ファイルには書き込まれません。
- クエリ履歴と監査ログはローカルの `%APPDATA%\Locus` に保存され、クエリ結果の行データは保存されません。

---

## FAQ

<details>
<summary><b>Production 接続で <code>SELECT</code> がデータを変更してしまう可能性はありますか？</b></summary>

ガードはクエリ文字列を検査するため、`SELECT` 内で呼び出されるユーザー定義関数の副作用までは判別できません。副作用のある既知の組み込み関数（`nextval`、`pg_terminate_backend`、`GET_LOCK` など）は書き込みとして扱われますが、ユーザー定義関数は対象外です。

</details>

<details>
<summary><b>アップデートはどのように機能しますか？</b></summary>

おおよそ 1 日に 1 回 GitHub で新バージョンを確認し、ステータスバーに通知します。更新はバックグラウンドでダウンロードされ、`minisign.pub` による署名検証後、**再起動して更新**を選択した時にのみ適用されます。各配布形式ごとにそのまま更新されます（インストーラー版は setup 実行、zip 版は `locus.exe` + `sidecar.exe` 置換、単一 exe は自己置換；Scoop 版は `scoop update` を使用）。更新確認は **設定 › このアプリと更新** でオフにできます。

</details>

<details>
<summary><b>ポータブルモードはどのように動作しますか？</b></summary>

ポータブル zip には `locus.exe` と同じフォルダに `data` フォルダが含まれています。このフォルダが存在し書き込み可能である限り、Locus が書き込むすべてのデータ（設定・接続・履歴・ログ・ダウンロード済み更新）は AppData ではなく `data` 内に保存されます。単一 exe をポータブル化したい場合は、同じフォルダに空の `data` フォルダを作成してください。

- 保存済みパスワードは、保存を行ったマシンの Windows 資格情報マネージャーに残ります。
- 既存の AppData は自動移行されません。必要に応じて Locus を終了し、`%APPDATA%\Locus` を `data` へコピーしてください。詳細は [docs/configuration.md](docs/configuration.md)。

</details>

<details>
<summary><b>Locus をリセットまたは完全に削除するには？</b></summary>

ポータブル版は `data` フォルダを削除してください。標準インストール版は `%APPDATA%\Locus`（設定・接続・履歴）と `%LOCALAPPDATA%\Locus`（ダウンロード済み更新・展開ヘルパー）を削除してください。

</details>

---

## コントリビュートとソースからのビルド

バグ報告やプルリクエストを歓迎します。[Issue](../../issues/new/choose) を作成する際は、データベースエンジン・バージョン・再現手順を記載し、パスワードや接続文字列は絶対に貼り付けないでください。セキュリティ報告については [SECURITY.md](SECURITY.md) をご覧ください。

**前提条件：** Windows または Linux、最新の安定版 Rust、Go（Oracle / SQL Server 用 sidecar のビルドに必要）。Linux のシステム依存パッケージは [CONTRIBUTING.md](CONTRIBUTING.md#linux) に記載されています。

```powershell
.\sidecar\build.ps1                                   # sidecar\bin\sidecar.exe をビルド
cargo build --release -p app                          # target\release\locus.exe をビルド
cargo build --release -p app --features embed-sidecar # sidecar 埋め込みの単一 exe をビルド
cargo test --workspace --lib --bins
```

> `Cargo.lock` は再生成しないでください：`gpui-kit` が特定スナップショットに固定されているため、再解決するとビルドに失敗します。
> アーキテクチャの詳細は [CONTRIBUTING.md](CONTRIBUTING.md)、[docs/configuration.md](docs/configuration.md)、[docs/README.md](docs/README.md) を参照してください。

---

## 謝辞とライセンス

- [GPUI](https://www.gpui.rs/) と `gpui-kit` で構築
- Spaces と縦型タブは [Arc](https://arc.net) に着想を得ています
- [LinuxDo](https://linux.do/) コミュニティに特別な感謝を

サードパーティコンポーネントのライセンス一覧は [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) に記載されています。
[**AGPL-3.0**](LICENSE) ライセンスのもとで公開されています。
