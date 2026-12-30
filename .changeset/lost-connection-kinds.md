---
default: patch
---

# Lost connections on Oracle, SQL Server, MySQL, MariaDB and PostgreSQL (killed sessions, server shutdown, idle timeouts, EOF, and a sidecar crash) are now recognised as lost so the next Run reconnects and open transactions are marked lost. SQL Server also no longer hangs on a killed or dropped connection or sends a blind KILL for a reused SPID after a sidecar crash.
