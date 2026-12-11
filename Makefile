# koshr: run what CI runs, before pushing.
#
#   make          list the targets
#   make ci       everything .github/workflows/ci.yml runs, cheapest first, plus the Windows and
#                 macOS compile checks (clippy over every test for each target)
#
# The toolchain and targets are whatever rust-toolchain.toml pins (the version CI installs), so a
# lint CI would raise is raised here too. Heavy targets run their cargo under the shared `heavy`
# lock when `heavy` is on PATH and CI is unset; override with `make ci HEAVY=`.

SHELL := /bin/bash
.DEFAULT_GOAL := help
.NOTPARALLEL:

NPROC := $(shell nproc 2>/dev/null || echo 4)
CARGO_JOBS ?= $(shell n=$$(( $(NPROC) - 2 )); [ $$n -ge 1 ] || n=1; echo $$n)
TARGETS := x86_64-pc-windows-msvc x86_64-apple-darwin aarch64-apple-darwin
# Lint and tests build the file-backed test resolver; the release build never does.
FEATURES := --features koshr/test-resolver

ifeq ($(origin HEAVY),undefined)
ifeq ($(CI),)
HEAVY := $(if $(shell command -v heavy 2>/dev/null),heavy compile)
else
HEAVY :=
endif
endif

.PHONY: help ci fmt secrets lint deny package cross test brand actionlint docs e2e e2e-sigillr image no-c

help: ## List the targets.
	@grep -hE '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  make %-10s %s\n", $$1, $$2}'

ci: ## Everything CI runs on Linux plus the cross-target checks, cheapest first (no-c only on a dependency change).
	@$(MAKE) --no-print-directory fmt
	@$(MAKE) --no-print-directory secrets
	@$(MAKE) --no-print-directory lint
	@$(MAKE) --no-print-directory deny
	@$(MAKE) --no-print-directory package
	@$(MAKE) --no-print-directory cross
	@$(MAKE) --no-print-directory test
	@if [ -d tests/brand ] && python3 -c "import pytest, cairosvg" >/dev/null 2>&1; then $(MAKE) --no-print-directory brand; \
	 else echo "brand: skipped"; fi
	@if [ -n "$(NO_C_CHANGED)" ]; then $(MAKE) --no-print-directory no-c; \
	 else echo "no-c: skipped (no dependency or toolchain change since $(BASE); run make no-c to force)"; fi
	@echo "make ci: all steps passed"

fmt: ## cargo fmt --check.
	cargo fmt --all -- --check

secrets: ## Scan the working tree and history for committed secrets (gitleaks; skipped when not installed).
	@if command -v gitleaks >/dev/null 2>&1; then \
		gitleaks git --no-banner --redact --verbose -c .gitleaks.toml .; \
	else echo "secrets: skipped (gitleaks not installed)"; fi

lint: ## cargo clippy over the workspace, warnings denied.
	$(HEAVY) cargo clippy --workspace --all-targets --locked $(FEATURES) -j$(CARGO_JOBS) -- -D warnings

deny: ## cargo-deny: advisories, licences, bans and sources (needs the advisory database).
	cargo deny --locked check advisories licenses bans sources

package: ## Package koshr-verify and koshr as crates.io would publish them (dry run, no rebuild; DEF-002).
	cargo publish -p koshr-verify -p koshr --locked --dry-run --no-verify

cross: ## Clippy over every test for Windows and macOS (compiles, does not link or run).
	@for t in $(TARGETS); do \
		echo "== $$t"; \
		$(HEAVY) cargo clippy --workspace --all-targets --locked $(FEATURES) -j$(CARGO_JOBS) --target $$t -- -D warnings || exit 1; \
	done

NEXTEST := $(shell cargo nextest --version >/dev/null 2>&1 && echo yes)

test: ## Workspace tests (cargo-nextest and doctests when nextest is installed).
ifeq ($(NEXTEST),yes)
	$(HEAVY) cargo nextest run --workspace --locked $(FEATURES) --build-jobs $(CARGO_JOBS) --no-fail-fast
	$(HEAVY) cargo test --workspace --doc --locked $(FEATURES) -j$(CARGO_JOBS)
else
	$(HEAVY) cargo test --workspace --locked $(FEATURES) -j$(CARGO_JOBS) --no-fail-fast
endif

brand: ## Brand asset checks (pytest over tests/brand; needs pytest and cairosvg).
	python3 -m pytest -q tests/brand

actionlint: ## Lint the workflow files.
	actionlint .github/workflows/*.yml

docs: ## Build the user guide (mdBook).
	mdbook build docs/guide

# The pre-receive hook under a real Forgejo container. Needs docker and the musl target; not part
# of `make ci`. It builds under the compile lock, then runs the container under the docker lock.
E2E_TARGET := x86_64-unknown-linux-musl
E2E_BIN = $(abspath $(or $(CARGO_TARGET_DIR),target))/$(E2E_TARGET)/debug/koshr
HEAVY_DOCKER ?= $(if $(HEAVY),heavy docker)

e2e: ## The verify hook under a Forgejo container (docker and the musl target; not part of ci).
	$(HEAVY) cargo build --locked -p koshr $(FEATURES) --target $(E2E_TARGET) -j$(CARGO_JOBS)
	$(HEAVY) cargo test --locked -p koshr $(FEATURES) --test hook --no-run -j$(CARGO_JOBS)
	KOSHR_E2E_BIN=$(E2E_BIN) $(HEAVY_DOCKER) cargo test --locked -p koshr $(FEATURES) --test hook -- --ignored --exact hook_runs_under_forgejo
	KOSHR_IMAGE=koshr:e2e $(HEAVY_DOCKER) cargo test --locked -p koshr --test image -- --ignored

# The verify hook against a local Sigillr from Sigillr's quickstart (MNT-003): one push signed by a
# bound key accepted, one signed by an unbound key refused. Needs docker and a Sigillr checkout
# (SIGILLR_REPO, default ../sigillr); not part of ci.
e2e-sigillr: ## The verify hook against a local Sigillr (docker and a Sigillr checkout; not part of ci).
	$(HEAVY) cargo build --locked -p koshr -j$(CARGO_JOBS)
	$(HEAVY_DOCKER) scripts/e2e-sigillr.sh $(abspath $(or $(CARGO_TARGET_DIR),target))/debug/koshr

# The container image from the release-profile musl binary, as the release's `image` job builds it
# (the context holds the binary as koshr-amd64). Local build for linux/amd64 only.
IMAGE ?= koshr:dev
IMAGE_VERSION = $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
IMAGE_TARGET_DIR = $(abspath $(or $(CARGO_TARGET_DIR),target))
IMAGE_CTX = $(IMAGE_TARGET_DIR)/image-context

image: ## Build the container image (IMAGE, default koshr:dev) from the musl binary (docker, musl target).
	$(HEAVY) cargo build --release --locked -p koshr --target $(E2E_TARGET) -j$(CARGO_JOBS)
	mkdir -p $(IMAGE_CTX)
	cp $(IMAGE_TARGET_DIR)/$(E2E_TARGET)/release/koshr $(IMAGE_CTX)/koshr-amd64
	$(HEAVY_DOCKER) docker build --platform linux/amd64 --build-arg VERSION=$(IMAGE_VERSION) -f Containerfile -t $(IMAGE) $(IMAGE_CTX)

# The no-C proof only changes when dependencies or the toolchain do, so `make ci` runs it only
# when this branch changes those files against BASE (CI also runs it nightly).
BASE ?= origin/main
NO_C_PATHS := Cargo.toml Cargo.lock rust-toolchain.toml
NO_C_CHANGED = $(shell { git diff --name-only $(BASE)...HEAD -- $(NO_C_PATHS); git diff --name-only HEAD -- $(NO_C_PATHS); } 2>/dev/null | head -1)

# Its own target directory: cargo does not rebuild for a changed CC, so reusing target/ would pass
# on artifacts a C compiler built.
no-c: ## Build everything, tests included, with no C compiler available (the build is the proof).
	CC=/bin/false CXX=/bin/false CARGO_TARGET_DIR=target/no-c $(HEAVY) cargo build --workspace --all-targets --locked -j$(CARGO_JOBS)
