# Commands

This page lists every command of the released binary.

| Command | What it does |
|---|---|
| `koshr --version` | Prints the installed version. |
| `koshr --help` | Prints the usage summary. |
| `koshr verify --pre-receive [--sigillr <url>] [--mirror <url>] [--pin <sha256//…>]…` | Runs as a git pre-receive hook: refuses a push carrying a commit or tag not signed by a key bound in Sigillr. See [The verify hook](verify-hook.md). |
| `koshr verify <range> [--ref <full ref name>] [--policy-ref <rev>] [--sigillr <url>] [--mirror <url>]` | Verifies every commit of a range (normally `A..B`) and names each refused one; what a CI job runs. See [The verify check in CI](verify-ci.md). |

Later releases add their commands here.
