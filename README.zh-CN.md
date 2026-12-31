<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg">
  <img src=".github/assets/logo.svg" alt="Locus" width="320">
</picture>

<h3>高负载下依然流畅的 GPU 渲染数据库客户端。</h3>

<p>
  Rust 打造 · 流式加载结果 · 生产环境默认只读保护 · 单一精简可执行文件
</p>

<p>
  <a href="../../releases"><img alt="Release" src="https://img.shields.io/github/v/release/sao-coding/locus?include_prereleases&style=flat-square&color=F8661A"></a>
  <a href="../../actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/sao-coding/locus/ci.yml?branch=main&label=CI&style=flat-square"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square">
  <img alt="Linux Experimental" src="https://img.shields.io/badge/Linux-Experimental-555555?style=flat-square">
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/License-AGPL--3.0-blue?style=flat-square"></a>
</p>

<p>
  <a href="../../releases/latest"><b>下载</b></a> ·
  <a href="#功能特性">功能特性</a> ·
  <a href="#支持的数据库">支持数据库</a> ·
  <a href="#性能实测">性能实测</a> ·
  <a href="#快捷键">快捷键</a> ·
  <a href="#常见问题">常见问题</a>
</p>

<p>
  <sub>
    <a href="README.md">English</a> ·
    <a href="README.zh-TW.md">繁體中文</a> ·
    <b>简体中文</b> ·
    <a href="README.ja.md">日本語</a>
  </sub>
</p>

<br>

<img src=".github/assets/redesign/hero-split.png" alt="Locus — GPU 渲染数据库工作区（浅色与深色模式）" width="100%">

<br>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>绝不卡顿</b><br>
      <sub>查询结果实时流式进入表格，输入、滚动与切换标签页始终顺畅——点击<b>取消</b>会真正中止服务端查询。</sub>
    </td>
    <td width="33%" valign="top">
      <b>生产环境保护锁</b><br>
      <sub>标记为 Production 的连接默认只读。写入需限时解锁、逐条确认，并自动写入本地审计日志。</sub>
    </td>
    <td width="33%" valign="top">
      <b>专注单一窗口</b><br>
      <sub>独立 Spaces、侧边垂直标签页、四分屏窗格与 <code>Ctrl+K</code> 命令面板，所有连接与查询结果触手可及。</sub>
    </td>
  </tr>
</table>

</div>

---

## 实际操作演示

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/hero-dark.gif">
    <img src=".github/assets/screenshots/hero-light.gif" alt="流式加载 30 万行数据，并通过 Ctrl+2、Ctrl+3、Ctrl+1 切换三个 Space" width="900">
  </picture>
  <br>
  <sub><b>实机录屏：</b>300,000 行数据实时流式加载不阻塞界面，并通过 <code>Ctrl+1…3</code> 在独立 Space 间瞬间切换。</sub>
</div>

---

## 功能特性

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/spaces-dark.png">
        <img src=".github/assets/screenshots/spaces-light.png" alt="Space 选项：名称、颜色与图标" width="100%">
      </picture>
      <br><br>
      <b>Spaces 与垂直标签页</b><br>
      <sub>按项目或环境将连接、标签页与结果归类到独立 Space，各自拥有专属配色与图标。支持最多 4 分屏窗格，并可用 <code>Ctrl+Shift+M</code> 单独放大任一窗格。</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/prod-dark.png">
        <img src=".github/assets/screenshots/prod-light.png" alt="Production 连接在解锁前自动拦截写入操作" width="100%">
      </picture>
      <br><br>
      <b>生产环境保护锁（Production Lock）</b><br>
      <sub>将敏感连接标记为 Production 即可防止误写。需要变更时可限时解锁、逐条确认写入语句，并保留完整本地审计日志。</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/diagram-dark.png">
        <img src=".github/assets/screenshots/diagram-light.png" alt="按外键自动绘制的交互式关系图" width="100%">
      </picture>
      <br><br>
      <b>交互式关系图（Relationship Diagram）</b><br>
      <sub>直接根据表外键生成 Schema 关系图。点击任一条连线即可将精确的 <code>JOIN</code> 语句插入当前查询编辑器。</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/palette-dark.png">
        <img src=".github/assets/screenshots/palette-light.png" alt="命令面板搜索命令、标签页、表与查询历史" width="100%">
      </picture>
      <br><br>
      <b>命令面板（Command Palette）</b><br>
      <sub>按下 <code>Ctrl+K</code> 即可搜索并跳转到命令、已打开标签页、表、Space 与查询历史，双手完全无需离开键盘。</sub>
    </td>
  </tr>
</table>

### 完整内置功能

<table>
  <tr>
    <td width="50%" valign="top">
      <b>SQL 与查询编辑</b>
      <ul>
        <li>语法高亮、查找／替换、SQL 格式化与智能自动补全</li>
        <li>具备外键感知的 <code>JOIN</code> 建议</li>
        <li>查询参数、已保存查询与可复用代码片段（Snippets）</li>
        <li>自动提交或手动事务（Commit / Rollback）与执行计划查看</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <b>流式结果表格</b>
      <ul>
        <li>实时流式表格，支持服务端取消、列筛选与选区统计</li>
        <li>行内外键快速预览：点击外键单元格旁的关联按钮，即可弹窗直接查看关联行，无需额外执行查询</li>
        <li>行内单元格编辑，安全包裹在事务中提交</li>
        <li>多格式数值查看器：纯文本、JSON 树形视图、Hex 与图片预览</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <b>Schema 与数据库管理</b>
      <ul>
        <li>分页式对象树，支持服务端搜索与表结构编辑器</li>
        <li>存储过程、函数、触发器与 Oracle Package 的源码查看与编译</li>
        <li>服务器活动监控：当前会话、终止查询与服务器变量</li>
        <li>内置 Redis 键浏览器、类型化数值查看器与命令窗口</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <b>导入、导出与 AI（MCP）</b>
      <ul>
        <li>支持 CSV／Excel 导入；导出为 CSV、xlsx、JSON、SQL <code>INSERT</code>、Markdown 与 HTML（支持服务端完整流式导出）</li>
        <li>SSH 隧道与操作系统凭据存储（Windows 凭据管理器 / Linux Keyring）</li>
        <li>内置本地 MCP 服务器（仅监听 <code>127.0.0.1</code>、默认关闭、Token 校验），可配合 Claude Code、Cursor 等 AI 客户端并按连接控制权限 —— 详见 <a href="docs/mcp.md">docs/mcp.md</a></li>
      </ul>
    </td>
  </tr>
</table>

---

## 支持的数据库

无需额外安装任何驱动。原生引擎直接以 Rust 运行；Oracle 与 SQL Server 通过随附的 `sidecar.exe` 连接。

| 数据库 | 驱动方式 | 核心支持 |
|---|---|---|
| **MySQL / MariaDB** | 内置（Rust） | 流式表格、会话、服务器变量、Routines |
| **PostgreSQL** | 内置（Rust） | 流式表格、Schemas、执行计划、事务控制 |
| **SQLite** | 内置（Rust） | 直接打开本地文件、快速行内编辑 |
| **Redis** | 内置（Rust） | 键浏览器、类型化查看器、命令窗口 |
| **Oracle** | 随附纯 Go（[go-ora](https://github.com/sijms/go-ora)） | Packages、Procedures、Triggers，免装 Instant Client |
| **SQL Server** | 随附纯 Go（[go-mssqldb](https://github.com/microsoft/go-mssqldb)） | 原生 TDS 支持、旧证书兼容选项 |

---

## 性能实测

<div align="center">
  <img src=".github/assets/compare-load.gif" alt="Locus（左）与 DBeaver（右）加载 1,000,000 行数据实测对比" width="900">
  <br>
  <sub><b>实时对比：</b>对 1,000,000 行、12 列的表执行 <code>SELECT *</code> —— Locus（左）对比 DBeaver 26.0.5（右）。</sub>
</div>

<br>

| 指标 | Locus | DBeaver 26.0.5 |
|---|---|---|
| **加载时间（1,000,000 行）** | **1.5 – 1.7 秒**（实测 3 次） | 2.9 秒（实测 1 次；第 2 次触发驱动报错） |
| **空闲内存** | **约 100 MB** | 约 340 MB |
| **加载完成后内存** | **约 360 MB** | 约 1.3 GB（峰值 1.4 GB） |
| **关闭标签页后内存** | **约 107 MB**（数秒内释放） | 约 1.37 GB（未释放） |

> 在较小数据量下 Locus 不一定更快——100,000 行数据两者都能在 1 秒内完成。

<details>
<summary>测试环境与方法</summary>

Intel Core i5-14400F、15.8 GB RAM、Windows 11、本地 MariaDB 11.8.5（`127.0.0.1`），未启用 TLS。Locus 为 release 构建且关闭单标签页行数上限（仍受设置中的 1,000,000 行内存上限约束；该表恰好为 1,000,000 行）。DBeaver 使用默认 1 GB 堆内存并将 fetch size 提高至 1,000,000（默认 200）以一次性加载全部数据。两者在独立会话中每秒采样约一次 Private Memory；DBeaver 仅测量一次，请将其视为单次观察结果而非正式基准测试。

</details>

---

## 下载

前往 [**GitHub Releases**](../../releases/latest) 下载最新版本。
Windows 版本需 **Windows 10 或 11（64-bit）**；实验性 Linux 版本需 **Ubuntu 22.04+**（或 glibc 2.35+ 的 64-bit 发行版）。

| 安装包 | 平台 | 说明 |
|---|---|---|
| `locus-<version>-windows-x64-setup.exe` | Windows | 用户级安装程序（无需管理员权限），附带开始菜单快捷方式与卸载程序。 |
| `locus-<version>-windows-x64-portable.zip` | Windows | 免安装便携版。解压到任意目录即可运行 `locus.exe`（与 `sidecar.exe` 同目录）。 |
| `locus-<version>-windows-x64.exe` | Windows | 单文件可执行程序。部分杀毒软件在首次启动解压辅助程序时可能误报，如遇此情况请改用安装版或 zip 版。 |
| `locus-<version>-linux-x64.AppImage` | Linux | 单文件 AppImage（`chmod +x` 后直接运行）。 |
| `locus-<version>-linux-x64.tar.gz` | Linux | 含桌面菜单项的压缩包：`tar -xzf locus-<version>-linux-x64.tar.gz -C ~/.local --strip-components=1`，重新登录一次即可。 |

> **说明：** Windows 二进制文件未经代码签名，首次启动时 SmartScreen 可能会弹窗提示。Linux 版密码保存在桌面 Keyring（GNOME Keyring / KWallet）中；若无法启动请安装 `libxkbcommon-x11`（Debian/Ubuntu 为 `libxkbcommon-x11-0`）。

<details>
<summary>校验下载文件（SHA256、GitHub Attestation、minisign）</summary>

```powershell
# 与 Release 页面上的 .sha256 文件比对
Get-FileHash .\locus-<version>-windows-x64.exe -Algorithm SHA256

# 使用 GitHub CLI 校验构建来源
gh attestation verify .\locus-<version>-windows-x64.exe --repo sao-coding/locus

# 校验 minisign 签名（公钥同时位于 minisign.pub）
minisign -Vm .\locus-<version>-windows-x64.exe -P RWRDNREpYa8EZ59rUGsAnTVNIMjNfUWhciyq6SgS2MpNZvMGj0yVAZ0s
```

</details>

---

## 快捷键

| 快捷键 | 操作 |
|---|---|
| `Ctrl+K` / `Ctrl+Shift+P` | 打开命令面板 |
| `Ctrl+Enter` / `F5` | 执行全部语句 |
| `Ctrl+Shift+Enter` | 执行光标所在语句（或选中内容） |
| `Ctrl+E` | 查看光标所在语句的执行计划 |
| `Ctrl+S` | 保存查询 |
| `Ctrl+T` / `Ctrl+W` | 新建标签页／关闭标签页 |
| `Ctrl+\` / `Ctrl+Shift+\` | 向右分屏／向下分屏 |
| `Ctrl+Shift+M` | 放大当前窗格 |
| `Ctrl+1…9` | 切换 Space |
| `Ctrl+Shift+O` | 查找 Space（按 `Enter` 返回上一个 Space） |
| `Ctrl+B` / `Ctrl+J` | 切换侧边栏／右侧面板 |
| `Ctrl+Shift+E` | 导出结果 |
| `Ctrl+,` | 打开设置 |

所有快捷键均可在 **设置 › 快捷键** 中自定义（保存在 `%APPDATA%\Locus\keymap.json`，详见 [docs/keymap.md](docs/keymap.md)）。

---

## 隐私

Locus **没有遥测**，也**无需账号**。

- 除你自行配置的数据库、SSH 主机与 Git 远程仓库外，唯一的网络请求是可关闭的每日 GitHub 更新检查（仅发送 `User-Agent: Locus/<version>`）。
- 内置 MCP 服务器默认关闭，且仅绑定到 `127.0.0.1`。
- 密码保存在 Windows 凭据管理器（或 Linux Keyring）中，绝不以明文写入文件。
- 查询历史与审计日志仅保存在本地 `%APPDATA%\Locus`，结果行不会持久化到磁盘。

---

## 常见问题

<details>
<summary><b>在 Production 连接上执行 <code>SELECT</code> 仍有可能修改数据吗？</b></summary>

保护机制检查的是语句文本，因此无法得知 `SELECT` 内调用的自定义函数具体做了什么。已知带副作用的内置函数（如 `nextval`、`pg_terminate_backend`、`GET_LOCK` 等）会被视为写入操作；用户自定义函数则不会。

</details>

<details>
<summary><b>自动更新是如何工作的？</b></summary>

Locus 约每天向 GitHub 检查一次新版本，并在状态栏提示。更新包会在后台下载，并使用 `minisign.pub` 验证签名后，等你点击**重启并更新**才会安装。每种安装形式均支持原地更新（安装版运行 setup、zip 版替换 `locus.exe` + `sidecar.exe`、单文件版原地替换；Scoop 安装请使用 `scoop update`）。也可在 **设置 › 关于与更新** 中关闭更新检查。

</details>

<details>
<summary><b>便携模式（Portable Mode）如何工作？</b></summary>

便携版 zip 在 `locus.exe` 同级附带一个 `data` 目录。只要该目录存在且可写，Locus 写入的所有内容（设置、连接、历史、日志、下载的更新）都会留在 `data` 中，不写入 AppData。单文件版只需在同级新建一个空的 `data` 目录即可启用便携模式。

- 已保存的密码仍存储在保存时所在电脑的 Windows 凭据管理器中。
- Locus 不会自动迁移已有的 AppData——如需迁移，请先退出 Locus 再将 `%APPDATA%\Locus` 复制到 `data` 目录中。详见 [docs/configuration.md](docs/configuration.md)。

</details>

<details>
<summary><b>如何重置或彻底卸载 Locus？</b></summary>

便携版直接删除 `data` 目录即可。标准安装版请删除 `%APPDATA%\Locus`（设置、连接、历史）与 `%LOCALAPPDATA%\Locus`（下载的更新与解压辅助程序）。

</details>

---

## 参与贡献与源码构建

欢迎提交 Bug 报告与 Pull Request。提交 [Issue](../../issues/new/choose) 时请注明数据库引擎、版本与复现步骤，切勿粘贴密码或连接字符串。安全问题请参见 [SECURITY.md](SECURITY.md)。

**环境要求：** Windows 或 Linux、近期稳定版 Rust，以及 Go（用于构建 Oracle / SQL Server sidecar）。Linux 系统依赖见 [CONTRIBUTING.md](CONTRIBUTING.md#linux)。

```powershell
.\sidecar\build.ps1                                   # 构建 sidecar\bin\sidecar.exe
cargo build --release -p app                          # 构建 target\release\locus.exe
cargo build --release -p app --features embed-sidecar # 构建内嵌 sidecar 的单文件可执行程序
cargo test --workspace --lib --bins
```

> 请勿重新生成 `Cargo.lock`：`gpui-kit` 锁定在特定快照版本，重新解析会导致构建失败。
> 架构与配置细节详见 [CONTRIBUTING.md](CONTRIBUTING.md)、[docs/configuration.md](docs/configuration.md) 与 [docs/README.md](docs/README.md)。

---

## 致谢与许可证

- 基于 [GPUI](https://www.gpui.rs/) 与 `gpui-kit` 构建
- Spaces 与垂直标签页灵感来自 [Arc](https://arc.net)
- 特别感谢 [LinuxDo](https://linux.do/) 社区

第三方组件许可证列表见 [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md)。
本项目采用 [**AGPL-3.0**](LICENSE) 许可证。
