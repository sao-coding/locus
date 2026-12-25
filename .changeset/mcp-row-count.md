---
default: minor
---

# When an MCP client asks to write to a Production connection, the dialog now shows how many rows a single UPDATE or DELETE matches, like the normal confirmation does. The count is read-only, stops after 5 seconds or when the dialog closes, and never holds up the answer.
