# The verify check in CI

`koshr verify <range>` runs the hook's check over a range of commits instead of a push. A CI job
runs it on every pull request (or merge request) and every push, so a repository hosted on
GitHub or GitLab, where you cannot install a pre-receive hook, still has every commit checked
against Sigillr, the identity registry.

## The command

```text
koshr verify <range> [--ref <full ref name>] [--policy-ref <rev>] [--sigillr <url>] [--mirror <url>]
```

- `<range>` is anything `git rev-list` takes, normally `A..B`. Every commit of
  `git rev-list --reverse <range>` is verified, oldest first.
- `--ref` is the branch the commits are going to, as a full ref name (`refs/heads/main`). The
  signers policy is applied for that branch.
- `--policy-ref` is where the signers policy (`.koshr/signers.toml`) is read from. It defaults
  to `A` of an `A..B` range, and to no policy for a range of another form. The policy is never
  read from the commits being checked, so a pull request cannot add its own author to it.
  When a policy file exists and `--ref` is missing, the command exits 2 and says so.
- `--sigillr` and `--mirror` name the Sigillr instance, as for the hook (else
  `KOSHR_SIGILLR_URL` and `KOSHR_SIGILLR_MIRROR`, else git config).

It prints one line per refused commit on standard output, with the full commit id and the
reason, then a count on standard error:

```text
3f2a9c81d0b4e5f60718293a4b5c6d7e8f901234 the object is not signed
koshr: 1 of 4 commits refused
```

When every commit passes it prints `koshr: 4 commits verified` and exits 0. It exits 1 when any
commit is refused, and 2 for a usage or configuration fault (a bad range, no Sigillr instance,
a policy without `--ref`).

## On GitHub

The repository ships a GitHub Action. Check out the full history, then run it:

```yaml
on: [pull_request, push]

jobs:
  koshr-verify:
    runs-on: ubuntu-24.04
    timeout-minutes: 10
    steps:
      - uses: actions/checkout@<full commit sha> # pin it
        with:
          fetch-depth: 0
      - uses: startr-trade/koshr@v<release>
        with:
          sigillr-url: https://sigillr.example.org
```

Inputs:

| Input | Required | What it is |
|---|---|---|
| `sigillr-url` | yes | the Sigillr instance's address |
| `mirror-url` | no | a Sigillr mirror to read from |
| `version` | no | the koshr release to install; default, the release the action's own ref names |

The action downloads the released binary for the runner (Linux or macOS, x86_64 or aarch64)
and checks its SHA-256 against the `.sha256` file published beside it before running anything; a
mismatch stops the job. If you pin the action to a commit rather than a release tag, set
`version`.

What it checks:

- On a pull request: `origin/<base branch>..<head of the pull request>`, for the base branch.
- On a push: the commits the push added (`<before>..<after>`), for the pushed ref. A new branch
  is checked for what it adds beyond the default branch.
- Any other event fails the job and names the event.

## On GitLab

Include the template and set two CI/CD variables, `KOSHR_SIGILLR_URL` and `KOSHR_VERSION`:

```yaml
include:
  - remote: https://raw.githubusercontent.com/startr-trade/koshr/v<release>/templates/koshr-verify.gitlab-ci.yml
```

The template adds a job `koshr-verify` with full history (`GIT_DEPTH: 0`). In merge request
pipelines it checks `$CI_MERGE_REQUEST_DIFF_BASE_SHA..$CI_COMMIT_SHA` for the target branch; on
pushes to protected branches it checks `$CI_COMMIT_BEFORE_SHA..$CI_COMMIT_SHA` for the pushed
branch. The job runs in the koshr container image,
`ghcr.io/startr-trade/koshr:<KOSHR_VERSION>`, which holds the released, scanned binary with `git`
and `ssh-keygen`; nothing is downloaded at run time. The image runs as user 10001 and has the
binary as its entrypoint, so `docker run ghcr.io/startr-trade/koshr:<release> verify <range>`
works the same anywhere.

## Make the check count

A check on a hosted service reports; it cannot stop a merge the service itself performs. A merge
button makes a merge commit signed by the service's own key, which Sigillr does not know, so the
push check on the target branch goes red and names that commit. To keep the history verified:

- make the check required for merging in the branch protection settings, and
- merge with [`koshr merge`](commands.md), which makes a merge commit you sign, rather than the
  service's merge button.
