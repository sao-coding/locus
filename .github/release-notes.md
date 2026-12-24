## Download
| File | |
|---|---|
| `locus-{version}-windows-x64-setup.exe` | Installer, Windows 10/11 x64. Installs for the current user (no admin) with a Start menu entry and an uninstaller. |
| `locus-{version}-windows-x64-portable.zip` | Portable, Windows 10/11 x64. Unzip anywhere and run `locus.exe`; keep `sidecar.exe` (the Oracle and SQL Server helper) next to it. |
| `locus-{version}-windows-x64.exe` | Single file, Windows 10/11 x64. Nothing to install; the helper is built in and unpacked to `%LOCALAPPDATA%\Locus\sidecar\` on first use, which some antivirus tools flag. Prefer the installer or the zip if yours does. |
| `locus-{version}-linux-x64.AppImage` | Linux x64 (experimental), glibc 2.35 or newer (Ubuntu 22.04). Single file: `chmod +x` it and run it. |
| `locus-{version}-linux-x64.tar.gz` | The same for Linux, with a menu entry: `tar -xzf locus-{version}-linux-x64.tar.gz -C ~/.local --strip-components=1`, then log out and in once. |
| `*.sha256` | SHA-256 checksums |
| `*.minisig` | minisign signatures, key `RWRDNREpYa8EZ59rUGsAnTVNIMjNfUWhciyq6SgS2MpNZvMGj0yVAZ0s` (`minisign.pub`) |
| `THIRD_PARTY_LICENSES.md` | Licenses of bundled dependencies |

Verify (PowerShell): `(Get-FileHash .\locus-{version}-windows-x64.exe).Hash -eq (Get-Content .\locus-{version}-windows-x64.exe.sha256).Split()[0]`
Verify (Linux): `sha256sum -c locus-{version}-linux-x64.AppImage.sha256`
Provenance: `gh attestation verify locus-{version}-windows-x64.exe -R sao-coding/locus`
Signature: `minisign -Vm locus-{version}-windows-x64.exe -P RWRDNREpYa8EZ59rUGsAnTVNIMjNfUWhciyq6SgS2MpNZvMGj0yVAZ0s`

> The exes are not code-signed yet, so Windows SmartScreen may warn on first run: choose "More info" → "Run anyway".

## What's changed
{changelog}
{extra}
