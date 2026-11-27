# The verify hook

`koshr verify --pre-receive` is a git pre-receive hook. Installed on any git server, it refuses a
push that carries a commit or tag whose signature does not verify against an identity bound in
Sigillr, the identity registry. A refused push changes no ref: git's pre-receive is all or nothing.

The hook reads the lines git gives it on standard input (`<old> <new> <ref>`, one per updated
ref) and checks every commit the push adds that no existing ref already reaches, and every
annotated tag it pushes. A branch deletion, or a new branch at a commit the server already has,
adds nothing and passes.

When it accepts a push it prints nothing and exits 0. When it refuses, it exits 1 and prints one
line per refused object, which git relays to the pusher as `remote: …`:

```text
remote: koshr: refused 3f2a9c81d0b4 on refs/heads/main: the object is not signed
```

After 50 such lines the rest are counted (`koshr: and 12 more`). A missing or wrong setting also
refuses the push, with a line saying what is missing, so a misconfigured hook never lets
unverified objects through.

## Installing on plain git

Put an executable `hooks/pre-receive` in the bare repository:

```sh
#!/bin/sh
exec koshr verify --pre-receive
```

```sh
chmod +x /srv/git/project.git/hooks/pre-receive
```

`koshr` must be on the `PATH` of the user the git server runs as, or give its full path.

## Installing on Forgejo

Forgejo keeps its own pre-receive hook and runs every script in `hooks/pre-receive.d/`. Put the
same script at `<repository>.git/hooks/pre-receive.d/koshr` and make it executable. Repositories
live under Forgejo's repository root (`/data/git/repositories/<owner>/<name>.git` in its
container image):

```sh
cd /data/git/repositories/owner/project.git
cat > hooks/pre-receive.d/koshr <<'EOF'
#!/bin/sh
exec koshr verify --pre-receive
EOF
chmod +x hooks/pre-receive.d/koshr
```

## Telling the hook where Sigillr is

The hook needs the address of the Sigillr instance. Each setting is taken from the command-line
flag, else the environment, else git config (in the repository, or system-wide with `--system`):

| Setting | Flag | Environment | git config |
|---|---|---|---|
| Instance address | `--sigillr <url>` | `KOSHR_SIGILLR_URL` | `koshr.sigillr` |
| Mirror to read from | `--mirror <url>` | `KOSHR_SIGILLR_MIRROR` | `koshr.sigillrMirror` |
| TLS key pins | `--pin <sha256//…>`, repeatable | `KOSHR_SIGILLR_PINS`, comma-separated | `koshr.sigillrPin`, one value per pin |

For example, for one repository:

```sh
git -C /srv/git/project.git config koshr.sigillr https://sigillr.example.org
```

or for every repository on the server, set `KOSHR_SIGILLR_URL` in the git server's environment.

## Pinning the Sigillr server's TLS key

A pin has the form `curl --pinnedpubkey` takes: `sha256//` and the base64 SHA-256 of the
server's public key. A value in another form is a configuration fault, and the hook refuses.

Take the pins from the Sigillr instance document, then obtain the same document over a second
channel (from the operator, or from another network) and compare the two: a pin fetched over the
connection it protects proves nothing on its own. Set both the current and the next pin, so a
renewal of the server's key does not lock pushes out:

```sh
git config --system --add koshr.sigillrPin 'sha256//<current pin>'
git config --system --add koshr.sigillrPin 'sha256//<next pin>'
```

A server key that matches no pin refuses every push, with its own reason.

## The signers policy

A repository may say who may sign which refs, in `.koshr/signers.toml`:

```toml
version = 1

[[rule]]
refs = ["refs/heads/main", "refs/tags/*"]
signers = ["alice", "bob"]
```

Rules are tried in order and the first one with a matching pattern decides. `*` matches any run
of characters without `/`, `**` any run. With no matching rule, or no file, any live identity may
sign.

The policy in force is the one the ref already has before the push, never the one being pushed:
a push that adds a signer to the file is judged by the file as it was. A new ref takes the policy
of the repository's default branch. A policy file that does not parse refuses every object pushed
to that ref, naming the line at fault.
