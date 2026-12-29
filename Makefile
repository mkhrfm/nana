CARGO_AUDIT_VERSION := 0.22.2
PREFIX ?= $(HOME)/.local

.PHONY: setup test audit verify ci install test-terminal-parser

setup:
	./scripts/install-hooks.sh
	cargo fetch --locked
	cargo install --locked --version $(CARGO_AUDIT_VERSION) cargo-audit

test:
	cargo test --locked

audit:
	@status=0; \
	cargo audit --deny unsound --file Cargo.lock || status=1; \
	cargo audit --deny unsound --file vendor/crossterm/Cargo.lock || status=1; \
	exit $$status

test-terminal-parser:
	# Upstream lib fixtures share ANSI color state and NO_COLOR. Isolate test
	# cases; threads spawned inside concurrency tests still run normally.
	python3 -m unittest tests.test_terminal_paste_sources
	NO_COLOR= cargo test --manifest-path vendor/crossterm/Cargo.toml --locked --lib --features use-dev-tty,event-stream -- --test-threads=1
	NO_COLOR= cargo test --manifest-path vendor/crossterm/Cargo.toml --locked --lib --features event-stream -- --test-threads=1
	cargo test --manifest-path vendor/crossterm/Cargo.toml --locked --doc --features use-dev-tty,event-stream
	cargo check --manifest-path vendor/crossterm/Cargo.toml --locked --examples --features use-dev-tty,event-stream

verify: audit
	cargo fmt --all -- --check
	cargo clippy --locked --all-targets -- -D warnings
	cargo test --locked
	$(MAKE) test-terminal-parser
	RUSTUP_TOOLCHAIN="$$(rustup show active-toolchain | cut -d ' ' -f1)" python3 scripts/run_acceptance.py

ci:
	./scripts/ci-secrets.sh
	$(MAKE) verify

install:
	cargo build --locked --release
	install -d "$(PREFIX)/bin"
	install -m 755 target/release/nana "$(PREFIX)/bin/nana"

WINDOWS_TEST_HOST ?=
WINDOWS_ARTIFACT_DIR ?= target/x86_64-pc-windows-gnu/release

.PHONY: verify-windows
verify-windows:
	python3 scripts/verify_windows.py "$(WINDOWS_TEST_HOST)" "$(WINDOWS_ARTIFACT_DIR)"
