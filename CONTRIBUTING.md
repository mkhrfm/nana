# Contributing to Nana

## Development environment

On macOS or Linux, install Git, rustup, a C linker, Make, Python 3.11 or later, curl, and Gitleaks.
Run `make setup` to set this repository's Git hooks path to `.githooks`, fetch dependencies, and install cargo-audit. The pre-commit hook runs Gitleaks on staged changes.

## Checking a change

1. Check the relevant [acceptance criteria](docs/acceptance.md). Add a reproduction for a bug or a test of the expected input and output for a feature.
2. Run `make test` for Rust tests. To run a single CLI or terminal test file, use a command such as `python3 scripts/run_acceptance.py --files tests/acceptance/test_cli.py`.
3. Run `make verify` for the dependency audit, formatting checks, Clippy, Rust and Crossterm tests, and Python acceptance tests. The audit requires network access.
4. In the pull request, explain why the change is needed, how you tested it, what passed or failed, and which environments remain untested. Pseudoterminal tests alone cannot verify physical key delivery or input method behavior.

See the [test guide](docs/testing.md), [CI setup](docs/ci.md), and [Windows tests](docs/windows-testing.md) for detailed procedures.
Before updating Crossterm, review the [local patches](vendor/crossterm/README.nana.md). For binary distributions, include dependency licenses and copyright notices as described in [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES).

## Releases

Use the release date and daily counter described in the [changelog](CHANGELOG.md). Update the package version in `Cargo.toml`, refresh the Nana entry in `Cargo.lock`, and document any incompatible configuration changes in the release notes.

Run the **Release archives** workflow on the release commit. Each native runner
builds with the lockfile, checks the staged executable's version and packages
the applicable dependency notices. To reproduce locally, run
`cargo build --release --locked` followed by `python3 scripts/package_release.py`.
Check the archives in `target/dist`. Publish the three archives and SHA256SUMS
only after CI and the packaging workflow pass on the same commit.
