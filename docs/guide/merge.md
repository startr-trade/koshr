# Merging a pull request

`koshr merge` merges a pull or merge request on a git host so that every commit that lands on the
target branch is still signed by a key bound to an identity in Sigillr. A host's merge button
makes its own commits, signed by the host or not at all; a repository behind the
[verify hook](verify-hook.md) refuses those. `koshr merge` runs on your machine, with your own
signing key, and pushes only commits it has verified.

```text
koshr merge <source> [--into <branch>] [--remote <name>] [--head <branch>] [--dry-run]
            [--sigillr <url>] [--mirror <url>]
```

| Option | Meaning |
|---|---|
| `<source>` | A branch on the remote, or a pull or merge request number. |
| `--into <branch>` | The target branch. Default: the remote's default branch (`refs/remotes/<remote>/HEAD`). |
| `--remote <name>` | The remote to merge on. Default: `origin`. |
| `--head <branch>` | The request's branch on the remote, when `<source>` is a number. |
| `--dry-run` | Do everything except the pushes, and print what would be pushed. |
| `--sigillr <url>`, `--mirror <url>` | The Sigillr instance, as for [the verify hook](verify-hook.md). |

Run it in a clone of the repository. It never touches your checkout, index or branches: the
rebase happens in a temporary worktree, which is removed however the command ends.

## Before you start

You need a signing key that git signs with. For an SSH key:

```sh
git config gpg.format ssh
git config user.signingkey ~/.ssh/id_ed25519.pub
```

The key must be bound to your identity in Sigillr, and the target branch's signers policy
(`.koshr/signers.toml`) must name you. Without `user.signingkey` the command stops before it
fetches anything.

## What it does

1. It fetches the remote. A request number is fetched from `refs/pull/<n>/head` (GitHub, Forgejo,
   Gitea), else `refs/merge-requests/<n>/head` (GitLab).
2. It verifies every incoming commit against Sigillr, under the signers policy the target branch
   has now. One commit that does not verify refuses the merge, and nothing changes.
3. If the target is an ancestor of the request, it **fast-forwards**: the target moves to the
   request's last commit, and every commit and signature lands unchanged. The host sees the
   request's commits on the target and marks it merged.
4. Otherwise it **rebases**. Each incoming commit is replayed on the target and signed with your
   key. The author, author date and message are kept, and a trailer records who signed the
   original:

   ```text
   Rebased-From: 3f2a9c81d0b4e5f60718293a4b5c6d7e8f901234 signed-by alice
   ```

   The rebased commits are verified again, with your key, before anything is pushed. The
   request's branch is pushed first (only if it is still where it was fetched), then the target.
   The target is never force-pushed.

On success it prints one line:

```text
koshr: merged 2 commits into main at 9c0e1f2a3b4c5d6e7f8091a2b3c4d5e6f7081920 (rebased)
```

## When it refuses

Every refusal is one `koshr:` line, and nothing on the remote changes.

| Line | What to do |
|---|---|
| `refused <commit> on refs/heads/<branch>: <reason>` | An incoming commit, or one of your rebased copies, does not verify. Fix the signature, the key's binding or the policy. |
| `<branch> has moved on; the author must rebase #<n>, or pass --head <branch> …` | A numbered request needs a rebase. Give its branch with `--head` if you can push to it, or ask the author to rebase. |
| `… is a merge commit …` | The request contains a merge commit and the target has moved on: the author rebases. |
| `<commit> does not apply on <branch>; the author must rebase` | A conflict. The author rebases, keeping their own signatures; the merge is then a fast-forward. |
| git's message, then `<branch> is untouched` | The request's branch could not be updated (no permission, or it moved). If it is a fork you cannot push to, the author rebases. |
| git's message, then `run koshr merge again` | The target moved while the command ran. The request's branch is already rebased, so the next run may be a fast-forward. |

## Exit status

| Code | Meaning |
|---|---|
| 0 | Merged, or nothing to merge. |
| 1 | Refused. |
| 2 | A usage or configuration fault: no signing key, no default branch (pass `--into`), or no Sigillr instance. |
