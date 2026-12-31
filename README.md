<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg">
  <img src=".github/assets/logo.svg" alt="Locus" width="320">
</picture>

<h3>A GPU-rendered database client that stays smooth under load.</h3>

<p>
  Written in Rust · Streaming results · Production-safe by default · One small executable
</p>

<p>
  <a href="../../releases"><img alt="Release" src="https://img.shields.io/github/v/release/sao-coding/locus?include_prereleases&style=flat-square&color=F8661A"></a>
  <a href="../../actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/sao-coding/locus/ci.yml?branch=main&label=CI&style=flat-square"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square">
  <img alt="Linux Experimental" src="https://img.shields.io/badge/Linux-Experimental-555555?style=flat-square">
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/License-AGPL--3.0-blue?style=flat-square"></a>
</p>

<p>
  <a href="../../releases/latest"><b>Download</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#supported-databases">Databases</a> ·
  <a href="#performance">Performance</a> ·
  <a href="#keyboard-shortcuts">Shortcuts</a> ·
  <a href="#faq">FAQ</a>
</p>

<p>
  <sub>
    <b>English</b> ·
    <a href="README.zh-TW.md">繁體中文</a> ·
    <a href="README.zh-CN.md">简体中文</a> ·
    <a href="README.ja.md">日本語</a>
  </sub>
</p>

<br>

<img src=".github/assets/redesign/hero-split.png" alt="Locus — GPU-rendered database workspace in Light and Dark mode" width="100%">

<br>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Zero Freezing</b><br>
      <sub>Results stream into the grid while queries run. Typing, scrolling, and switching tabs stay fluid—and <b>Cancel</b> actually stops the query on the server.</sub>
    </td>
    <td width="33%" valign="top">
      <b>Production Locked</b><br>
      <sub>Production connections are read-only by default. Writes require a timed unlock, per-statement confirmation, and land in a local audit log.</sub>
    </td>
    <td width="33%" valign="top">
      <b>One Focused Window</b><br>
      <sub>Isolated Spaces, vertical tabs, 4-way split panes, and a <code>Ctrl+K</code> command palette keep every connection and result within reach.</sub>
    </td>
  </tr>
</table>

</div>

---

## See It in Action

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/hero-dark.gif">
    <img src=".github/assets/screenshots/hero-light.gif" alt="Streaming 300,000 rows, then switching between three Spaces with Ctrl+2, Ctrl+3 and Ctrl+1" width="900">
  </picture>
  <br>
  <sub><b>Real-time capture:</b> 300,000 rows stream in without blocking the UI, then <code>Ctrl+1…3</code> switches between isolated Spaces.</sub>
</div>

---

## Features

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/spaces-dark.png">
        <img src=".github/assets/screenshots/spaces-light.png" alt="Space options: name, colors and icon" width="100%">
      </picture>
      <br><br>
      <b>Spaces & Vertical Tabs</b><br>
      <sub>Group connections, tabs, and results into isolated Spaces—each with its own color and icon. Split your workspace into up to 4 panes and zoom any pane with <code>Ctrl+Shift+M</code>.</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/prod-dark.png">
        <img src=".github/assets/screenshots/prod-light.png" alt="Production connection blocks writes until unlocked" width="100%">
      </picture>
      <br><br>
      <b>Production Lock</b><br>
      <sub>Mark sensitive connections as Production to block accidental writes. Unlock temporarily when you mean it, confirm each write statement, and keep a full local audit trail.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/diagram-dark.png">
        <img src=".github/assets/screenshots/diagram-light.png" alt="Interactive relationship diagram drawn from foreign keys" width="100%">
      </picture>
      <br><br>
      <b>Relationship Diagram</b><br>
      <sub>Explore schema relationships generated directly from foreign keys. Click any connecting line to insert the exact <code>JOIN</code> into your active query.</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/screenshots/palette-dark.png">
        <img src=".github/assets/screenshots/palette-light.png" alt="Command palette searching commands, tabs, tables and history" width="100%">
      </picture>
      <br><br>
      <b>Command Palette</b><br>
      <sub>Press <code>Ctrl+K</code> to jump straight to commands, open tabs, tables, Spaces, and query history without lifting your hands from the keyboard.</sub>
    </td>
  </tr>
</table>

### Everything Built In

<table>
  <tr>
    <td width="50%" valign="top">
      <b>SQL & Querying</b>
      <ul>
        <li>Syntax highlighting, find & replace, formatting, and smart completion</li>
        <li>Foreign-key-aware <code>JOIN</code> suggestions</li>
        <li>Query parameters, saved queries, and reusable snippets</li>
        <li>Auto-commit or manual transactions (Commit / Rollback) & execution plans</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <b>Streaming Results</b>
      <ul>
        <li>Live streaming grid with server-side cancel, filters, and selection stats</li>
        <li>Inline foreign-key peek: click the relation button beside any FK cell to inspect the referenced row in an instant popup—no extra query needed</li>
        <li>Inline cell editing applied safely inside a transaction</li>
        <li>Rich value viewer: text, JSON tree, hex, and image preview</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <b>Schema & Administration</b>
      <ul>
        <li>Paged object tree with server-side search & table structure editor</li>
        <li>Source & compile for stored procedures, functions, triggers, and Oracle packages</li>
        <li>Server activity monitor: active sessions, kill query, and server variables</li>
        <li>Built-in Redis key browser, typed value viewers, and command window</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <b>Import, Export & AI (MCP)</b>
      <ul>
        <li>Import from CSV and Excel; export to CSV, xlsx, JSON, SQL <code>INSERT</code>, Markdown, and HTML (including full server streaming)</li>
        <li>SSH tunnels & OS credential storage (Windows Credential Manager / Linux keyring)</li>
        <li>Built-in local MCP server (<code>127.0.0.1</code>, off by default, token-protected) for Claude Code, Cursor, and other AI clients with per-connection access controls — see <a href="docs/mcp.md">docs/mcp.md</a></li>
      </ul>
    </td>
  </tr>
</table>

---

## Supported Databases

Zero extra drivers to install. Native engines run directly in Rust; Oracle and SQL Server connect through the bundled `sidecar.exe` shipped with every build.

| Database | Driver | Highlights |
|---|---|---|
| **MySQL / MariaDB** | Built-in (Rust) | Streaming grid, sessions, variables, routines |
| **PostgreSQL** | Built-in (Rust) | Streaming grid, schemas, execution plans, transactions |
| **SQLite** | Built-in (Rust) | Direct local file path, fast inline editing |
| **Redis** | Built-in (Rust) | Key browser, typed value viewers, command window |
| **Oracle** | Bundled pure-Go ([go-ora](https://github.com/sijms/go-ora)) | Packages, procedures, triggers, no Instant Client required |
| **SQL Server** | Bundled pure-Go ([go-mssqldb](https://github.com/microsoft/go-mssqldb)) | Native TDS support, legacy certificate option |

---

## Performance

<div align="center">
  <img src=".github/assets/compare-load.gif" alt="Locus (left) and DBeaver (right) loading 1,000,000 rows" width="900">
  <br>
  <sub><b>Real-time comparison:</b> <code>SELECT *</code> on a 1,000,000-row, 12-column table — Locus (left) vs. DBeaver 26.0.5 (right).</sub>
</div>

<br>

| Metric | Locus | DBeaver 26.0.5 |
|---|---|---|
| **Load time (1,000,000 rows)** | **1.5 – 1.7 s** (3 runs) | 2.9 s (1 run; 2nd run hit a driver error) |
| **Idle memory** | **~100 MB** | ~340 MB |
| **Memory right after load** | **~360 MB** | ~1.3 GB (peak 1.4 GB) |
| **Memory after closing tab** | **~107 MB** (within seconds) | ~1.37 GB (not released) |

> Locus is not always faster on smaller sets—on 100,000 rows both finish in under a second.

<details>
<summary>Measurement methodology</summary>

Intel Core i5-14400F, 15.8 GB RAM, Windows 11, MariaDB 11.8.5 on localhost (`127.0.0.1`), no TLS. Locus is the release build with per-tab row limit off (a 1,000,000-row memory cap in Settings still applies; this table has exactly 1,000,000 rows). DBeaver uses its default 1 GB heap with fetch size raised to 1,000,000 (default is 200) so it loads everything at once. Private memory was sampled ~1×/s in separate sessions; DBeaver was measured once, so treat its column as a single observation rather than a formal benchmark.

</details>

---

## Download

Get the latest build from [**GitHub Releases**](../../releases/latest).
Windows builds require **Windows 10 or 11 (64-bit)**. Experimental Linux builds require **Ubuntu 22.04+** (or any 64-bit distro with glibc 2.35+).

| Package | Platform | Description |
|---|---|---|
| `locus-<version>-windows-x64-setup.exe` | Windows | Per-user installer (no admin required) with Start menu entry and uninstaller. |
| `locus-<version>-windows-x64-portable.zip` | Windows | Portable archive. Unzip anywhere and run `locus.exe` alongside `sidecar.exe`. |
| `locus-<version>-windows-x64.exe` | Windows | Single-file executable. Some AV tools flag it when unpacking the helper on first launch; use the installer or zip if yours does. |
| `locus-<version>-linux-x64.AppImage` | Linux | Single-file AppImage (`chmod +x` and run). |
| `locus-<version>-linux-x64.tar.gz` | Linux | Tarball with menu entry: `tar -xzf locus-<version>-linux-x64.tar.gz -C ~/.local --strip-components=1`, then re-login once. |

> **Notes:** Windows binaries are not code-signed, so SmartScreen may prompt on first launch. On Linux, passwords are stored in your desktop keyring (GNOME Keyring / KWallet); if Locus fails to start, install `libxkbcommon-x11` (`libxkbcommon-x11-0` on Debian/Ubuntu).

<details>
<summary>Verify your download (SHA256, GitHub attestation, minisign)</summary>

```powershell
# Compare with the .sha256 file on the release page
Get-FileHash .\locus-<version>-windows-x64.exe -Algorithm SHA256

# Verify build provenance with GitHub CLI
gh attestation verify .\locus-<version>-windows-x64.exe --repo sao-coding/locus

# Verify minisign signature (public key also in minisign.pub)
minisign -Vm .\locus-<version>-windows-x64.exe -P RWRDNREpYa8EZ59rUGsAnTVNIMjNfUWhciyq6SgS2MpNZvMGj0yVAZ0s
```

</details>

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+K` / `Ctrl+Shift+P` | Open Command Palette |
| `Ctrl+Enter` / `F5` | Run all statements |
| `Ctrl+Shift+Enter` | Run statement at cursor (or selection) |
| `Ctrl+E` | Explain statement at cursor |
| `Ctrl+S` | Save query |
| `Ctrl+T` / `Ctrl+W` | New tab / close tab |
| `Ctrl+\` / `Ctrl+Shift+\` | Split right / split down |
| `Ctrl+Shift+M` | Zoom current pane |
| `Ctrl+1…9` | Switch Space |
| `Ctrl+Shift+O` | Find a Space (`Enter` returns to the last one) |
| `Ctrl+B` / `Ctrl+J` | Toggle sidebar / right panel |
| `Ctrl+Shift+E` | Export results |
| `Ctrl+,` | Open Settings |

Customize any binding in **Settings › Shortcuts** (saved in `%APPDATA%\Locus\keymap.json`; see [docs/keymap.md](docs/keymap.md)).

---

## Privacy

Locus has **no telemetry** and **no account**.

- Apart from the databases, SSH hosts, and Git remotes you configure, the only network request is an optional daily update check to GitHub sending only `User-Agent: Locus/<version>`.
- The optional MCP server is off by default and binds strictly to `127.0.0.1`.
- Passwords are stored in Windows Credential Manager (or Linux keyring), never written to plaintext files.
- Query history and audit logs stay locally in `%APPDATA%\Locus`; result rows are never persisted there.

---

## FAQ

<details>
<summary><b>Can a <code>SELECT</code> still modify data on a Production connection?</b></summary>

The guard inspects the statement text, so it cannot know what a custom function called inside a `SELECT` does. Known built-ins with side effects (`nextval`, `pg_terminate_backend`, `GET_LOCK`, etc.) are treated as writes; user-defined functions are not.

</details>

<details>
<summary><b>How do updates work?</b></summary>

About once a day, Locus checks GitHub for a newer release and notifies you in the status bar. Updates download in the background and only install when you choose **Restart and update** after verifying the minisign signature against `minisign.pub`. Each install type updates in place (installer runs setup, zip swaps `locus.exe` + `sidecar.exe`, single exe replaces itself; Scoop installs use `scoop update`). Update checks can be turned off in **Settings › About and updates**.

</details>

<details>
<summary><b>How does Portable mode work?</b></summary>

The portable zip includes a `data` folder next to `locus.exe`. While present and writable, everything Locus writes (settings, connections, history, logs, downloaded updates) stays inside `data` instead of AppData. To make the single exe portable, create an empty `data` folder next to it.

- Saved passwords remain in Windows Credential Manager on the machine where they were saved.
- Locus never migrates existing AppData automatically—quit Locus and copy `%APPDATA%\Locus` into `data` if needed. See [docs/configuration.md](docs/configuration.md).

</details>

<details>
<summary><b>How do I reset or completely remove Locus?</b></summary>

For portable copies, delete the `data` folder. For standard installs, delete `%APPDATA%\Locus` (settings, connections, history) and `%LOCALAPPDATA%\Locus` (downloaded updates and unpacked helper).

</details>

---

## Contributing & Building from Source

Bug reports and pull requests are welcome. When opening an [issue](../../issues/new/choose), please include your database engine, version, and steps to reproduce—and never paste passwords or connection strings. For security reports, see [SECURITY.md](SECURITY.md).

**Prerequisites:** Windows or Linux, recent stable Rust, and Go (for the Oracle / SQL Server sidecar). Linux system dependencies are listed in [CONTRIBUTING.md](CONTRIBUTING.md#linux).

```powershell
.\sidecar\build.ps1                                   # builds sidecar\bin\sidecar.exe
cargo build --release -p app                          # builds target\release\locus.exe
cargo build --release -p app --features embed-sidecar # single-file exe with embedded sidecar
cargo test --workspace --lib --bins
```

> Do not regenerate `Cargo.lock`: `gpui-kit` is pinned to a snapshot and a fresh resolve breaks the build.
> See [CONTRIBUTING.md](CONTRIBUTING.md), [docs/configuration.md](docs/configuration.md), and [docs/README.md](docs/README.md) for architecture details.

---

## Acknowledgements & License

- Built with [GPUI](https://www.gpui.rs/) and `gpui-kit`
- Spaces & vertical tabs inspired by [Arc](https://arc.net)
- Special thanks to the [LinuxDo](https://linux.do/) community

Third-party component licenses are listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
Licensed under [**AGPL-3.0**](LICENSE).
