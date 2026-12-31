<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg">
  <img src=".github/assets/logo.svg" alt="Locus" width="320">
</picture>

<h3>高負載下依然流暢的 GPU 渲染資料庫用戶端。</h3>

<p>
  Rust 打造 · 串流載入結果 · 正式環境預設唯讀保護 · 單一精簡執行檔
</p>

<p>
  <a href="../../releases"><img alt="Release" src="https://img.shields.io/github/v/release/sao-coding/locus?include_prereleases&style=flat-square&color=F8661A"></a>
  <a href="../../actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/sao-coding/locus/ci.yml?branch=main&label=CI&style=flat-square"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square">
  <img alt="Linux Experimental" src="https://img.shields.io/badge/Linux-Experimental-555555?style=flat-square">
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/License-AGPL--3.0-blue?style=flat-square"></a>
</p>

<p>
  <a href="../../releases/latest"><b>下載</b></a> ·
  <a href="#功能特色">功能特色</a> ·
  <a href="#支援的資料庫">支援資料庫</a> ·
  <a href="#效能實測">效能實測</a> ·
  <a href="#快捷鍵">快捷鍵</a> ·
  <a href="#常見問題">常見問題</a>
</p>

<p>
  <sub>
    <a href="README.md">English</a> ·
    <b>繁體中文</b> ·
    <a href="README.zh-CN.md">简体中文</a> ·
    <a href="README.ja.md">日本語</a>
  </sub>
</p>

<br>

<img src=".github/assets/redesign/hero-split.png" alt="Locus — GPU 渲染資料庫工作區（淺色與深色模式）" width="100%">

<br>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>絕不卡頓</b><br>
      <sub>查詢結果即時串流進入表格，輸入、捲動與切換分頁始終順暢——按下<b>取消</b>會真正中止伺服器端查詢。</sub>
    </td>
    <td width="33%" valign="top">
      <b>正式環境保護鎖</b><br>
      <sub>標記為 Production 的連線預設唯讀。寫入需限時解鎖、逐筆確認，並自動寫入本機稽核紀錄。</sub>
    </td>
    <td width="33%" valign="top">
      <b>專注單一視窗</b><br>
      <sub>獨立 Spaces、側邊垂直分頁、四分割窗格與 <code>Ctrl+K</code> 命令面板，所有連線與查詢結果觸手可及。</sub>
    </td>
  </tr>
</table>

</div>

---

## 實際操作畫面

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/hero-dark.gif">
    <img src=".github/assets/screenshots/hero-light.gif" alt="串流載入 30 萬筆資料，並透過 Ctrl+2、Ctrl+3、Ctrl+1 切換三個 Space" width="900">
  </picture>
  <br>
  <sub><b>實機錄影：</b>300,000 筆資料即時串流載入不凍結畫面，並以 <code>Ctrl+1…3</code> 在獨立 Space 間瞬間切換。</sub>
</div>

---

## 功能特色

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/spaces-dark.png">
        <img src=".github/assets/screenshots/spaces-light.png" alt="Space 設定：名稱、色彩與圖示" width="100%">
      </picture>
      <br><br>
      <b>Spaces 與垂直分頁</b><br>
      <sub>依專案或環境將連線、分頁與結果整理進獨立 Space，各自擁有專屬配色與圖示。支援最多 4 分割窗格，並可用 <code>Ctrl+Shift+M</code> 單獨放大任一窗格。</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/prod-dark.png">
        <img src=".github/assets/screenshots/prod-light.png" alt="Production 連線在解鎖前自動攔截寫入操作" width="100%">
      </picture>
      <br><br>
      <b>正式環境保護鎖（Production Lock）</b><br>
      <sub>將敏感連線標記為 Production 即可防止誤寫。需要變更時可限時解鎖、逐條確認寫入語句，並保留完整本機稽核紀錄。</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/diagram-dark.png">
        <img src=".github/assets/screenshots/diagram-light.png" alt="依外鍵自動繪製的互動式關聯圖" width="100%">
      </picture>
      <br><br>
      <b>互動式關聯圖（Relationship Diagram）</b><br>
      <sub>直接依資料表外鍵產生 Schema 關聯圖。點擊任一條關聯線即可將精確的 <code>JOIN</code> 語句插入目前的查詢編輯器。</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/palette-dark.png">
        <img src=".github/assets/screenshots/palette-light.png" alt="命令面板搜尋命令、分頁、資料表與查詢紀錄" width="100%">
      </picture>
      <br><br>
      <b>命令面板（Command Palette）</b><br>
      <sub>按下 <code>Ctrl+K</code> 即可搜尋並跳轉至命令、開啟的分頁、資料表、Space 與查詢紀錄，雙手完全不需離開鍵盤。</sub>
    </td>
  </tr>
</table>

### 完整內建功能

<table>
  <tr>
    <td width="50%" valign="top">
      <b>SQL 與查詢編輯</b>
      <ul>
        <li>語法高亮、尋找／取代、SQL 格式化與智慧自動補全</li>
        <li>具備外鍵感知的 <code>JOIN</code> 建議</li>
        <li>查詢參數、已儲存查詢與可重用片段（Snippets）</li>
        <li>自動認可或手動交易（Commit / Rollback）與執行計畫檢視</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <b>串流結果表格</b>
      <ul>
        <li>即時串流表格，支援伺服器端取消、欄位篩選與選取統計</li>
        <li>行內外鍵快速預覽：點擊外鍵儲存格旁的關聯按鈕，即可以彈窗直接檢視關聯資料列，無需額外下查詢</li>
        <li>行內儲存格編輯，安全包裹於交易中套用</li>
        <li>多元數值檢視器：純文字、JSON 樹狀檢視、Hex 與圖片預覽</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <b>Schema 與資料庫管理</b>
      <ul>
        <li>分頁式物件樹，支援伺服器端搜尋與資料表結構編輯器</li>
        <li>預存程序、函式、觸發程序與 Oracle Package 的原始碼檢視與編譯</li>
        <li>伺服器活動監控：目前連線工作階段、中止查詢與伺服器變數</li>
        <li>內建 Redis 鍵值瀏覽器、型別化數值檢視器與命令視窗</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <b>匯入、匯出與 AI（MCP）</b>
      <ul>
        <li>支援 CSV／Excel 匯入；匯出為 CSV、xlsx、JSON、SQL <code>INSERT</code>、Markdown 與 HTML（含伺服器端完整串流匯出）</li>
        <li>SSH 通道與作業系統憑證存放（Windows 認證管理員 / Linux Keyring）</li>
        <li>內建本機 MCP 伺服器（僅監聽 <code>127.0.0.1</code>、預設關閉、Token 驗證），可搭配 Claude Code、Cursor 等 AI 用戶端並依連線控管權限 —— 詳見 <a href="docs/mcp.md">docs/mcp.md</a></li>
      </ul>
    </td>
  </tr>
</table>

---

## 支援的資料庫

不需額外安裝任何驅動程式。原生引擎直接以 Rust 執行；Oracle 與 SQL Server 透過隨附的 `sidecar.exe` 連線。

| 資料庫 | 驅動方式 | 重點支援 |
|---|---|---|
| **MySQL / MariaDB** | 內建（Rust） | 串流表格、工作階段、伺服器變數、Routines |
| **PostgreSQL** | 內建（Rust） | 串流表格、Schemas、執行計畫、交易控制 |
| **SQLite** | 內建（Rust） | 直接開啟本機檔案、快速行內編輯 |
| **Redis** | 內建（Rust） | 鍵值瀏覽器、型別化檢視器、命令視窗 |
| **Oracle** | 隨附純 Go（[go-ora](https://github.com/sijms/go-ora)） | Packages、Procedures、Triggers，免裝 Instant Client |
| **SQL Server** | 隨附純 Go（[go-mssqldb](https://github.com/microsoft/go-mssqldb)） | 原生 TDS 支援、舊憑證相容選項 |

---

## 效能實測

<div align="center">
  <img src=".github/assets/compare-load.gif" alt="Locus（左）與 DBeaver（右）載入 1,000,000 筆資料實測比較" width="900">
  <br>
  <sub><b>即時對比：</b>對 1,000,000 筆、12 欄位的資料表執行 <code>SELECT *</code> —— Locus（左）對比 DBeaver 26.0.5（右）。</sub>
</div>

<br>

| 指標 | Locus | DBeaver 26.0.5 |
|---|---|---|
| **載入時間（1,000,000 筆）** | **1.5 – 1.7 秒**（實測 3 次） | 2.9 秒（實測 1 次；第 2 次發生驅動錯誤） |
| **閒置記憶體** | **約 100 MB** | 約 340 MB |
| **載入完成後記憶體** | **約 360 MB** | 約 1.3 GB（峰值 1.4 GB） |
| **關閉分頁後記憶體** | **約 107 MB**（數秒內釋放） | 約 1.37 GB（未釋放） |

> 在較小資料量下 Locus 不一定領先——100,000 筆資料兩者都能在 1 秒內完成。

<details>
<summary>測試環境與方法</summary>

Intel Core i5-14400F、15.8 GB RAM、Windows 11、本機 MariaDB 11.8.5（`127.0.0.1`），未啟用 TLS。Locus 為 release 建置且關閉單一分頁列數上限（仍受設定中的 1,000,000 列記憶體上限保護；此表剛好為 1,000,000 列）。DBeaver 使用預設 1 GB Heap 並將 fetch size 調高至 1,000,000（預設 200）以一次載入全部資料。兩者於獨立工作階段中每秒約取樣一次 Private Memory；DBeaver 僅量測一次，請視為單次觀察紀錄而非正式基準測試。

</details>

---

## 下載

前往 [**GitHub Releases**](../../releases/latest) 下載最新版本。
Windows 版本需 **Windows 10 或 11（64-bit）**；實驗性 Linux 版本需 **Ubuntu 22.04+**（或 glibc 2.35+ 的 64-bit 發行版）。

| 安裝套件 | 平台 | 說明 |
|---|---|---|
| `locus-<version>-windows-x64-setup.exe` | Windows | 使用者層級安裝程式（免系統管理員權限），附開始功能表捷徑與解除安裝程式。 |
| `locus-<version>-windows-x64-portable.zip` | Windows | 免安裝可攜版。解壓縮至任意資料夾即可執行 `locus.exe`（與 `sidecar.exe` 同目錄）。 |
| `locus-<version>-windows-x64.exe` | Windows | 單一執行檔。部分防毒軟體會在首次啟動解壓輔助程式時誤報，若遇到請改用安裝版或 zip 版。 |
| `locus-<version>-linux-x64.AppImage` | Linux | 單一 AppImage 檔案（`chmod +x` 後直接執行）。 |
| `locus-<version>-linux-x64.tar.gz` | Linux | 含桌面選單項目的壓縮檔：`tar -xzf locus-<version>-linux-x64.tar.gz -C ~/.local --strip-components=1`，重新登入一次即可。 |

> **注意事項：** Windows 執行檔未經程式碼簽章，首次啟動時 SmartScreen 可能會跳出提示。Linux 版密碼儲存於桌面 Keyring（GNOME Keyring / KWallet）；若無法啟動請安裝 `libxkbcommon-x11`（Debian/Ubuntu 為 `libxkbcommon-x11-0`）。

<details>
<summary>驗證下載檔案（SHA256、GitHub Attestation、minisign）</summary>

```powershell
# 比對 Release 頁面上的 .sha256 雜湊值
Get-FileHash .\locus-<version>-windows-x64.exe -Algorithm SHA256

# 使用 GitHub CLI 驗證建置來源
gh attestation verify .\locus-<version>-windows-x64.exe --repo sao-coding/locus

# 驗證 minisign 簽章（公鑰亦收錄於 minisign.pub）
minisign -Vm .\locus-<version>-windows-x64.exe -P RWRDNREpYa8EZ59rUGsAnTVNIMjNfUWhciyq6SgS2MpNZvMGj0yVAZ0s
```

</details>

---

## 快捷鍵

| 快捷鍵 | 功能 |
|---|---|
| `Ctrl+K` / `Ctrl+Shift+P` | 開啟命令面板 |
| `Ctrl+Enter` / `F5` | 執行全部語句 |
| `Ctrl+Shift+Enter` | 執行游標所在語句（或選取範圍） |
| `Ctrl+E` | 檢視游標所在語句的執行計畫 |
| `Ctrl+S` | 儲存查詢 |
| `Ctrl+T` / `Ctrl+W` | 新增分頁／關閉分頁 |
| `Ctrl+\` / `Ctrl+Shift+\` | 向右分割／向下分割 |
| `Ctrl+Shift+M` | 放大目前窗格 |
| `Ctrl+1…9` | 切換 Space |
| `Ctrl+Shift+O` | 尋找 Space（按 `Enter` 返回上一個 Space） |
| `Ctrl+B` / `Ctrl+J` | 顯示／收合側欄或右側面板 |
| `Ctrl+Shift+E` | 匯出查詢結果 |
| `Ctrl+,` | 開啟設定 |

所有快捷鍵皆可在 **設定 › 快捷鍵** 自訂（儲存於 `%APPDATA%\Locus\keymap.json`，詳見 [docs/keymap.md](docs/keymap.md)）。

---

## 隱私

Locus **沒有遙測**，也**不需要帳號**。

- 除了你自行設定的資料庫、SSH 主機與 Git 遠端外，唯一的網路請求為可關閉的每日 GitHub 更新檢查（僅送出 `User-Agent: Locus/<version>`）。
- 內建 MCP 伺服器預設關閉，且僅綁定於 `127.0.0.1`。
- 密碼儲存於 Windows 認證管理員（或 Linux Keyring），絕不以明文寫入檔案。
- 查詢紀錄與稽核紀錄皆保留於本機 `%APPDATA%\Locus`，查詢結果列不會被寫入磁碟保存。

---

## 常見問題

<details>
<summary><b>在 Production 連線上執行 <code>SELECT</code> 仍有可能修改資料嗎？</b></summary>

保護機制會檢查語句文字，因此無法得知 `SELECT` 內呼叫的自訂函式實際執行了什麼。已知具副作用的內建函式（如 `nextval`、`pg_terminate_backend`、`GET_LOCK` 等）會被視為寫入操作；使用者自訂函式則不會。

</details>

<details>
<summary><b>自動更新是如何運作的？</b></summary>

Locus 約每天向 GitHub 檢查一次新版本，並在狀態列通知你。更新會在背景下載，並使用 `minisign.pub` 驗證簽章後，待你點擊**重新啟動並更新**才會套用。各安裝形式皆支援原地更新（安裝版執行 setup、zip 版替換 `locus.exe` + `sidecar.exe`、單一執行檔自我替換；Scoop 安裝請使用 `scoop update`）。你也可以在 **設定 › 關於與更新** 關閉更新檢查。

</details>

<details>
<summary><b>可攜版（Portable 模式）如何運作？</b></summary>

可攜版 zip 在 `locus.exe` 同層附帶一個 `data` 資料夾。只要該資料夾存在且可寫入，Locus 寫入的所有資料（設定、連線、查詢紀錄、Log、下載的更新檔）都會留在 `data` 內，不寫入 AppData。單一執行檔只要在同層建立空的 `data` 資料夾即可啟用可攜模式。

- 已儲存的密碼仍存放於儲存當下那台電腦的 Windows 認證管理員中。
- Locus 不會自動搬移既有的 AppData——如需搬移，請先關閉 Locus 再將 `%APPDATA%\Locus` 複製到 `data` 中。詳見 [docs/configuration.md](docs/configuration.md)。

</details>

<details>
<summary><b>如何重設或完整移除 Locus？</b></summary>

可攜版直接刪除 `data` 資料夾即可。標準安裝版請刪除 `%APPDATA%\Locus`（設定、連線、查詢紀錄）與 `%LOCALAPPDATA%\Locus`（下載的更新檔與解壓輔助程式）。

</details>

---

## 參與貢獻與從原始碼建置

歡迎回報問題與提交 Pull Request。建立 [Issue](../../issues/new/choose) 時請附上資料庫引擎、版本與重現步驟，並切勿貼上密碼或連線字串。安全性回報請參閱 [SECURITY.md](SECURITY.md)。

**環境需求：** Windows 或 Linux、近期穩定版 Rust，以及 Go（用於建置 Oracle / SQL Server sidecar）。Linux 系統相依套件清單請見 [CONTRIBUTING.md](CONTRIBUTING.md#linux)。

```powershell
.\sidecar\build.ps1                                   # 建置 sidecar\bin\sidecar.exe
cargo build --release -p app                          # 建置 target\release\locus.exe
cargo build --release -p app --features embed-sidecar # 建置內嵌 sidecar 的單一執行檔
cargo test --workspace --lib --bins
```

> 請勿重新產生 `Cargo.lock`：`gpui-kit` 鎖定於特定快照版本，重新解析會導致建置失敗。
> 架構與設定細節請參閱 [CONTRIBUTING.md](CONTRIBUTING.md)、[docs/configuration.md](docs/configuration.md) 與 [docs/README.md](docs/README.md)。

---

## 致謝與授權

- 基於 [GPUI](https://www.gpui.rs/) 與 `gpui-kit` 建置
- Spaces 與垂直分頁靈感來自 [Arc](https://arc.net)
- 特別感謝 [LinuxDo](https://linux.do/) 社群

第三方元件授權清單請見 [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md)。
本專案採用 [**AGPL-3.0**](LICENSE) 授權。
