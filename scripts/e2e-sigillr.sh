#!/usr/bin/env bash
# MNT-003: `koshr verify --pre-receive` against a Sigillr run locally from its quickstart.
#
#   scripts/e2e-sigillr.sh <koshr binary>
#
# Starts a local Sigillr with Sigillr's own quickstart (a released image), registers an identity,
# binds an SSH signing key to it through Sigillr's challenge flow, pins the instance's TLS key and
# pushes twice into a bare repository whose pre-receive hook is koshr: a commit signed by the bound
# key (accepted) and one signed by a key bound to nobody (refused). Prints a transcript naming the
# koshr, client and server versions. Needs docker, git 2.34+, ssh-keygen, openssl, curl, python3.
# Not part of `make ci`; `make e2e-sigillr` runs it under the docker lock.
#
# Environment:
#   SIGILLR_REPO   a Sigillr checkout, for scripts/quickstart.sh (default ../sigillr)
#   SIGILLR_IMAGE  the server image (default ghcr.io/startr-trade/sigillr:0.2.2)
#   SIGILLR_PORT   the loopback port (default 28443)
#   KEEP=1         leave the work folder and the containers for inspection
#
# Exit codes: 0 both pushes behaved as expected; 1 a step or an expectation failed; 2 usage.
set -euo pipefail

koshr="${1:-}"
if [ -z "$koshr" ] || [ ! -x "$koshr" ]; then
  echo "usage: scripts/e2e-sigillr.sh <koshr binary>" >&2
  exit 2
fi
koshr="$(cd "$(dirname "$koshr")" && pwd)/$(basename "$koshr")"
root="$(cd "$(dirname "$0")/.." && pwd)"
sigillr_repo="$(cd "${SIGILLR_REPO:-$root/../sigillr}" && pwd)"
image="${SIGILLR_IMAGE:-ghcr.io/startr-trade/sigillr:0.2.2}"
port="${SIGILLR_PORT:-28443}"
work="$(mktemp -d)"
state="$work/sigillr"
public="sigillr.localhost"
login="login.sigillr.localhost"

export SIGILLR_QUICKSTART_DIR="$state" SIGILLR_QUICKSTART_PORT="$port"
export SIGILLR_QUICKSTART_IMAGE="$image" SIGILLR_QUICKSTART_PROJECT="koshr-e2e-sigillr"

cleanup() {
  if [ "${KEEP:-}" = 1 ]; then
    echo "e2e: kept $work and the compose project koshr-e2e-sigillr" >&2
    return
  fi
  "$sigillr_repo/scripts/quickstart.sh" --down >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

step() { printf '\n== %s\n' "$1"; }
die() { echo "e2e: FAILED: $1" >&2; exit 1; }

step "versions"
echo "koshr:          $("$koshr" --version)"
client="$(awk '/^name = "sigillr-client"$/{f=1;next} f&&/^version/{print $3;exit}' "$root/Cargo.lock" | tr -d '"')"
src="$(awk '/^name = "sigillr-client"$/{f=1;next} f&&/^source/{print $3;exit}' "$root/Cargo.lock" | tr -d '"')"
echo "sigillr-client: $client (${src:-not from a registry})"
docker pull -q "$image" >/dev/null
echo "sigillr server: $image ($(docker image inspect --format '{{index .RepoDigests 0}}' "$image"))"
[ -n "$client" ] || die "no sigillr-client in Cargo.lock"
echo "ok e2e_sigillr_names_versions"

step "local Sigillr (quickstart)"
"$sigillr_repo/scripts/quickstart.sh" --yes >"$work/quickstart.log" 2>&1 || { tail -n 30 "$work/quickstart.log" >&2; die "quickstart"; }
user_id="$(head -n1 "$state/client/user-id")"
echo "registered user_id: $user_id"

# A request to the login host, logged in with the quickstart's client certificate.
login_curl() {
  curl -sS --noproxy '*' --resolve "$login:$port:127.0.0.1" --cacert "$state/tls/login.crt" \
    --cert "$state/client/client.crt" --key "$state/client/client.key" "$@"
}
# The value of a hidden input in an HTML page.
field() { # <file> <name>
  python3 -I -c 'import html,re,sys
m=re.search(r"name=\"%s\" value=\"([^\"]*)\"" % re.escape(sys.argv[2]), open(sys.argv[1]).read())
print(html.unescape(m.group(1)) if m else "")' "$1" "$2"
}

step "bind an SSH signing key"
ssh-keygen -q -t ed25519 -N '' -C '' -f "$work/bound"
ssh-keygen -q -t ed25519 -N '' -C '' -f "$work/unbound"
login_curl -o "$work/keys.html" "https://$login:$port/me/signing-keys"
csrf="$(field "$work/keys.html" csrf)"
[ -n "$csrf" ] || die "no challenge form on /me/signing-keys"
login_curl -o "$work/challenge.html" --data-urlencode "csrf=$csrf" --data-urlencode kind=ssh \
  "https://$login:$port/me/signing-keys/challenge"
challenge_id="$(field "$work/challenge.html" challenge_id)"
[ -n "$challenge_id" ] || die "no challenge issued"
# The download link holds the message exactly, percent-encoded.
python3 -I -c 'import re,sys,urllib.parse
m=re.search(r"href=\"data:text/plain;charset=utf-8,([^\"]*)\"", open(sys.argv[1]).read())
sys.stdout.write(urllib.parse.unquote(m.group(1)))' "$work/challenge.html" >"$work/sigillr-challenge.txt"
ssh-keygen -q -Y sign -f "$work/bound" -n sigillr "$work/sigillr-challenge.txt"
bind_args=(--data-urlencode "csrf=$(field "$work/challenge.html" csrf)"
  --data-urlencode "challenge_id=$challenge_id"
  --data-urlencode "public_key=$(cat "$work/bound.pub")"
  --data-urlencode "signature=$(cat "$work/sigillr-challenge.txt.sig")")
notice_version="$(field "$work/challenge.html" notice_version)"
if [ -n "$notice_version" ]; then
  bind_args+=(--data-urlencode "notice_version=$notice_version"
    --data-urlencode "notice_sha256=$(field "$work/challenge.html" notice_sha256)"
    --data-urlencode notice_ack=yes)
fi
code="$(login_curl -o "$work/bind.html" -w '%{http_code}' "${bind_args[@]}" "https://$login:$port/me/signing-keys")"
[ "$code" = 303 ] || { sed 's/<[^>]*>//g' "$work/bind.html" | grep -v '^\s*$' | tail -n 8 >&2; die "binding answered $code"; }
fp_bound="$(ssh-keygen -lf "$work/bound.pub" | awk '{print $2}')"
fp_unbound="$(ssh-keygen -lf "$work/unbound.pub" | awk '{print $2}')"
# The lookup takes the hex form (`ssh:<64 hex>`): the base64 form holds `/` and `+`.
hex_bound="$(python3 -I -c 'import base64,sys; s=sys.argv[1].split(":",1)[1]; print(base64.b64decode(s+"="*(-len(s)%4)).hex())' "$fp_bound")"
echo "bound key:   $fp_bound"
echo "unbound key: $fp_unbound"
key_status() { python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["status"])' "$1"; }
# The lookup the hook will make, retried while the index catches up.
for _ in $(seq 1 20); do
  code="$(curl -sS --noproxy '*' --resolve "$public:$port:127.0.0.1" --cacert "$state/tls/public.crt" \
    -o "$work/lookup.json" -w '%{http_code}' "https://$public:$port/v1/keys/ssh:$hex_bound")"
  # A key is valid from the moment after its binding: wait until the registry says `active`.
  [ "$code" = 200 ] && [ "$(key_status "$work/lookup.json")" = active ] && break
  sleep 1
done
[ "$code" = 200 ] || die "the bound key's lookup answered $code"
[ "$(key_status "$work/lookup.json")" = active ] || die "the bound key is $(key_status "$work/lookup.json"), never active"
echo "lookup: $(cat "$work/lookup.json")"

step "pin the instance's TLS key"
pin="sha256//$(openssl x509 -in "$state/tls/public.crt" -pubkey -noout | openssl pkey -pubin -outform DER | openssl dgst -sha256 -binary | base64)"
echo "pin: $pin"

step "a bare repository with koshr as its pre-receive hook"
git init -q --bare -b main "$work/server.git"
cat >"$work/server.git/hooks/pre-receive" <<EOF
#!/bin/sh
SSL_CERT_FILE='$state/tls/public.crt'
KOSHR_SIGILLR_URL='https://$public:$port'
KOSHR_SIGILLR_PINS='$pin'
export SSL_CERT_FILE KOSHR_SIGILLR_URL KOSHR_SIGILLR_PINS
exec '$koshr' verify --pre-receive
EOF
chmod +x "$work/server.git/hooks/pre-receive"
# The repository's own hooks folder, whatever core.hooksPath the machine's global config sets.
git -C "$work/server.git" config core.hooksPath hooks
git init -q -b main "$work/client"
g() { git -C "$work/client" -c user.name=e2e -c user.email=e2e@invalid -c gpg.format=ssh -c commit.gpgsign=true "$@"; }

step "push 1: a commit signed by the bound key (expect accepted)"
echo one >"$work/client/a.txt"
g add a.txt
g -c user.signingkey="$work/bound" commit -q -m "signed by the bound key"
if g push "$work/server.git" main:main 2>&1 | tee "$work/push1.log"; then :; else die "push 1 was refused"; fi
[ "$(git -C "$work/server.git" rev-parse main)" = "$(g rev-parse HEAD)" ] || die "push 1 did not move the server's main"
echo "accepted: the server's main is $(g rev-parse HEAD), signed by $fp_bound, which the registry binds to $user_id"
echo "ok e2e_sigillr_accepts_bound_key"

step "push 2: a commit signed by a key bound to nobody (expect refused)"
echo two >>"$work/client/a.txt"
g -c user.signingkey="$work/unbound" commit -q -am "signed by an unbound key"
if g push "$work/server.git" main:main 2>&1 | tee "$work/push2.log"; then die "push 2 was accepted"; fi
grep -q "refused $(g rev-parse --short=12 HEAD) on refs/heads/main" "$work/push2.log" || die "push 2's refusal does not name the commit"

step "result"
echo "server main: $(git -C "$work/server.git" rev-parse main) (push 1's commit; push 2 refused)"
[ "$(git -C "$work/server.git" rev-parse main)" = "$(g rev-parse HEAD~1)" ] || die "the server's main moved"
echo "ok e2e_sigillr_refuses_unbound_key"
echo "e2e: PASS"
