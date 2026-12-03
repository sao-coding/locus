---
default: minor
---

# Three Windows downloads: the installer and a new portable zip ship `sidecar.exe` next to `locus.exe` instead of embedding it, so nothing is unpacked at run time (an exe that unpacks and starts another one trips some antivirus tools); the single-file `locus-<version>-windows-x64.exe` still embeds it. "Restart and update" keeps each copy the kind it is: an installed copy runs the new setup, a zip copy replaces `locus.exe` and `sidecar.exe` from the new signed zip (all or nothing), and the single exe replaces itself. `LOCUS_SIDECAR` set to something that is not a file is now an error instead of being skipped.

The portable zip now keeps everything next to the program: it ships a `data` folder beside `locus.exe`, and when that folder exists Locus writes settings, connections, history, logs, the audit log and downloaded updates there instead of AppData (`LOCUS_DATA_DIR` still comes first). Create a `data` folder next to the single exe to make it portable too; the installer and Scoop are unchanged. Updating a portable copy leaves `data` untouched. If `data` cannot be written to, Locus uses AppData for that run and says so. Saved passwords stay in Windows Credential Manager on this computer and do not travel with the folder. Existing AppData data is not copied automatically; see docs/configuration.md.
