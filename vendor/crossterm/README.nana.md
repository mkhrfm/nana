# Nana's Crossterm 0.29.0 patch

This directory contains the published `crossterm` 0.29.0 crate, under the
upstream MIT license in `LICENSE`. Upstream repository:
https://github.com/crossterm-rs/crossterm

- Published crate SHA-256: `d8b9f2e4c67f833b660cdb0a3523065869fb35570177239812ed4c905aeff87b`.
- Upstream VCS revision: `36d95b26a26e64b0f8c12edfe11f410a6d56a812`
  (also retained in `.cargo_vcs_info.json`).
- `Cargo.toml.orig` retains upstream configuration. The normalized `Cargo.toml`
  enables the existing `filedescriptor` poll dependency for both Unix backends.
- A separate `Cargo.lock` is explicitly tracked, so standalone
  vendor unit/doc/example tests run with `--locked` independently of Nana's lock.
- Registry installation marker `.cargo-ok` is omitted.

Maintained changes:

1. `src/event.rs`: distinct `Event::PasteRejected` and exhaustive documentation
   examples. Accepted events remain `Event::Paste(String)`.
2. `src/event/source/unix/parser.rs`: shared Unix parser, bounded raw receive,
   exact lossy UTF-8 length accounting, rejection/drain, boundary tests.
3. `src/event/source/unix.rs`, `tty.rs`, `mio.rs`: use the shared parser; check
   deadlines between 1024-byte reads; retain mio readiness until WouldBlock;
   service resize/wake readiness between batches. Mio rechecks level readiness
   before every read, keeping blocking tty descriptors safe without changing flags.
4. `source_tests.rs` and a test-only `PollTimeout::expire`: deterministic
   read/deadline boundary and signal/wake tests
   compiled with blocking descriptors for both backends, including resume without
   a fresh readiness edge. A root Python regression exercises the public event API
   through actual blocking PTYs under both backend feature sets.
5. `src/terminal/sys/unix.rs`: remove two redundant closure parentheses which
   emitted warnings when the upstream crate became a local path dependency.
6. `.gitignore`: retain the standalone Cargo.lock in version control.
7. The `event-stream-futures` example runs the event loop with the existing
   Futures executor. It replaces `event-stream-async-std` and removes the
   standalone crate's `async-std` dev dependency.

The root `make test-terminal-parser` target runs both vendored `--lib` suites
with an empty `NO_COLOR` and `--test-threads=1`. Upstream color fixtures mutate
process-global ANSI state and environment variables while other tests format
colors. The known initial environment and serial test-case scheduling isolate
those fixtures; threads explicitly spawned inside tests remain concurrent.
No upstream assertions or test cases are removed or relaxed.

Published text is normalized from CRLF to LF and trailing whitespace is removed
so the vendored addition passes Nana's diff checks. Only changed Rust files are
rustfmt-formatted; the remaining source is otherwise kept as supplied. When updating upstream, rebase this maintained delta, regenerate
both lockfiles deliberately, and run `make test-terminal-parser` plus the full
Nana `make verify`. See [Nana acceptance criteria](../../docs/acceptance.md) for paste handling.

Nana omits upstream GitHub and Travis CI configuration.
Two upstream documentation links were adjusted for files in this source tree.
