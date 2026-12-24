---
default: patch
---

# Production: unlocking a connection now also works for query tabs that were already in use. On PostgreSQL and MySQL such a tab stayed read-only, so its next INSERT failed, and on PostgreSQL every statement after it with "current transaction is aborted", even after Rollback. That message now names the error that came first and has a Rollback button next to it.
