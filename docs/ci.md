# Continuous integration

## Running the checks

Check out the target commit with its full history. Install Git, Python 3.11 or later, curl, rustup, and the toolchain specified in [rust-toolchain.toml](../rust-toolchain.toml). Run the following commands from the repository root.

```sh
export CI=true
# Use the pinned toolchain even when tests invoke Cargo in a temporary directory.
toolchain=$(rustup show active-toolchain)
export RUSTUP_TOOLCHAIN="${toolchain%% *}"
make setup
make ci
```

`CI=true` skips local Git hook installation during setup. For local development, use `make setup` and `make verify`. For the full CI checks, run `make ci`.

`make ci` fails if any of these checks fail.

1. [The secret scan](../scripts/ci-secrets.sh) downloads a pinned version of Gitleaks, verifies the published checksum, and scans Git history. Uncommitted changes are outside that scan.
2. `make verify` runs the dependency audit, formatting checks, Clippy, and tests with Rust 1.101.0, the pinned toolchain and the minimum version declared in [Cargo.toml](../Cargo.toml).

## Checking a pull request

[GitHub Actions](../.github/workflows/ci.yml) runs the Ubuntu job on pushes to `main` and pull request updates. Before merging, match the full commit SHA to the CI run ID and verify that all checks passed. Record local results separately.

## Dependency audit

`make setup` installs a pinned version of cargo-audit. `make audit` requires network access to update the RustSec Advisory Database. It checks both the root `Cargo.lock` and `vendor/crossterm/Cargo.lock`, which covers standalone Crossterm tests, documentation, and examples. A vulnerability or an `unsound` advisory in either lockfile fails the audit.

An `unmaintained` advisory produces a warning. Syntect 5.3.0 uses [yaml-rust](https://rustsec.org/advisories/RUSTSEC-2024-0320.html) to load bundled syntax definitions at build time and [bincode](https://rustsec.org/advisories/RUSTSEC-2025-0141.html) to generate and load compiled syntax data. Track these warnings until a compatible release or a change to syntax data generation and loading resolves them.

For each audit exception, document the advisory ID, rationale, and review date in `.cargo/audit.toml` and the review. Avoid blanket exclusions.

See [Windows testing](windows-testing.md) for the Windows-specific test procedure.
