# Commands

This page lists every command of the released binary.

| Command | What it does |
|---|---|
| `koshr --version` | Prints the installed version. |
| `koshr --help` | Prints the usage summary. |
| `koshr verify --pre-receive [--sigillr <url>] [--mirror <url>] [--pin <sha256//…>]…` | Runs as a git pre-receive hook: refuses a push carrying a commit or tag not signed by a key bound in Sigillr. See [The verify hook](verify-hook.md). |

Later releases add their commands here.
