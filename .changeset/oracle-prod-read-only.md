---
default: patch
---

# Oracle: locked Production connections now enforce `SET TRANSACTION READ ONLY` on the server as a second line of defence (DML is refused; DDL, PL/SQL `COMMIT`, and autonomous transactions are not stopped by it)
