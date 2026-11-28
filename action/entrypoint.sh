#!/bin/sh
# Works out the range and the ref from GitHub's event, then runs `koshr verify`.
#
# From the runner: GITHUB_EVENT_NAME, GITHUB_BASE_REF, GITHUB_SHA, GITHUB_REF.
# From action.yml (github.event): PR_HEAD_SHA, BEFORE, DEFAULT_BRANCH.
# The Sigillr instance reaches koshr as KOSHR_SIGILLR_URL (and KOSHR_SIGILLR_MIRROR).
set -eu

case "${GITHUB_EVENT_NAME:-}" in
    pull_request)
        range="origin/${GITHUB_BASE_REF}..${PR_HEAD_SHA}"
        ref="refs/heads/${GITHUB_BASE_REF}"
        ;;
    push)
        case "${BEFORE:-}" in
            # Not all zeros: the commits this push added.
            *[!0]*) range="${BEFORE}..${GITHUB_SHA}" ;;
            # All zeros, a new branch: what it adds beyond the default branch.
            *) range="origin/${DEFAULT_BRANCH}..${GITHUB_SHA}" ;;
        esac
        ref="${GITHUB_REF}"
        ;;
    *)
        echo "koshr: the event \"${GITHUB_EVENT_NAME:-}\" is not one koshr verify checks: run it on pull_request or push" >&2
        exit 2
        ;;
esac

exec koshr verify "$range" --ref "$ref"
