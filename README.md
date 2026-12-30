# Nana

Nana is a terminal text editor written in Rust. Select text with the keyboard or mouse, edit at multiple cursors, search and replace with regular expressions, and highlight code by language.

![Rust source in Nana with the dark theme](docs/images/dark.png)

## Features

- **Large files.** Open a document without loading it all into memory. Nana reads pages on demand and uses temporary disk space for edits. See [storage limits](docs/bounded-storage.md).
- **Editing.** Work with Unicode graphemes, rectangular selections, multiple cursors, keyboard macros, and undo and redo.
- **Navigation.** Jump between marks, search incrementally, and keep enclosing declarations visible with Sticky Scroll.
- **Customization.** Choose UI and syntax themes independently. Bind keys by mode and define command aliases.
- **Completion.** Press Ctrl+W for suggestions from the document or configure an OpenAI-compatible server.

<details>
<summary>See the light theme, multiple cursors, command list, and inline completion</summary>

| Light theme | Editing three names at once |
| --- | --- |
| ![Light theme](docs/images/light.png) | ![Three cursors inserting a prefix](docs/images/multi.png) |
| **Command list** | **Inline completion** |
| ![Commands with shortcut hints](docs/images/commands.png) | ![A suggested line of Rust](docs/images/ai.png) |

These images show terminal output captured from Nana in an 80 × 26 tmux pane. The completion example uses a local mock server.

</details>

## Platforms

| Target | Verification |
| --- | --- |
| macOS | Local Rust tests, pseudoterminal tests, and system clipboard checks |
| Linux | [Ubuntu CI workflow](.github/workflows/ci.yml). Check the run for the commit you use. |
| Windows 11 x64 | Windows Terminal and local NTFS. See the [Windows test procedure](docs/windows-testing.md). |

## Install

### Shell installer

On Apple Silicon macOS or x86-64 / ARM64 Linux (glibc or musl), run
the following command to install or update to the latest release.
The selected release must include your platform. Version 2026.1230.1
only includes Apple Silicon and x86-64 glibc builds for this installer.

```sh
curl -fsSL https://raw.githubusercontent.com/mkhrfm/nana/main/install.sh | sh
```

This runs code from the current main branch. To inspect it first, download
it into an empty directory and read it before running the last command.
Omit `--version` to select the latest release.

```sh
curl -fsSL https://raw.githubusercontent.com/mkhrfm/nana/main/install.sh -o install.sh
cat install.sh
sh install.sh --version 2026.1230.1 --prefix "$HOME/.local"
```

The installer uses curl, tar with gzip support, awk, grep, mktemp and
either sha256sum or shasum. Linux detection uses getconf or ldd.
It checks the archive against the release's SHA256SUMS before running
the binary. This check depends on the integrity of the release itself.

By default it replaces any regular file at `~/.local/bin/nana` and refuses
symlinks. Use an absolute prefix to install into another prefix's `bin`
directory. No sudo is needed for a user-owned prefix. The installer leaves
your settings and shell startup files alone. If needed, add
`export PATH="$HOME/.local/bin:$PATH"` to your shell profile.
Check `command -v nana` and `nana --version`. See [Uninstall](#uninstall)
for removal instructions.

### Homebrew

On Apple Silicon macOS or x86-64 Linux with glibc, install the prebuilt
binary from the [Nana tap](https://github.com/mkhrfm/homebrew-tap).

```sh
brew install mkhrfm/tap/nana
nana --version
```

To update, run `brew update` and `brew upgrade mkhrfm/tap/nana`.
If you previously installed from source, use `command -v nana` to check
which copy your shell runs.

### Scoop (Windows x64)

With Scoop and Git installed, register this repository as a bucket once,
then install Nana. Scoop manages the command shim and installation directory.

```powershell
scoop bucket add mkhrfm-nana https://github.com/mkhrfm/nana.git
scoop install mkhrfm-nana/nana
nana --version
```

Run `scoop update` followed by `scoop update nana` to update. To remove
Nana and the bucket, run `scoop uninstall nana` and
`scoop bucket rm mkhrfm-nana`. The bucket tracks the version in
[`bucket/nana.json`](bucket/nana.json), which can lag behind GitHub Releases.

### PowerShell installer (Windows x64)

In Windows PowerShell 5.1 or PowerShell 7, run this command to install
or update the latest release without administrator privileges. It runs
code from the current main branch.

```powershell
& ([scriptblock]::Create((Invoke-RestMethod -Uri 'https://raw.githubusercontent.com/mkhrfm/nana/main/install.ps1')))
```

To inspect the script before running it, download it to an empty directory.
The example selects a specific version and installation directory.

```powershell
Invoke-WebRequest -UseBasicParsing -Uri 'https://raw.githubusercontent.com/mkhrfm/nana/main/install.ps1' -OutFile install.ps1
Get-Content -LiteralPath .\install.ps1
.\install.ps1 -Version 2026.1230.1 -InstallDir "$env:LOCALAPPDATA\Programs\Nana\bin"
```

The installer verifies SHA-256 against the release's `SHA256SUMS` and checks
the extracted executable's version. Close Nana before updating. Choose a
directory outside Scoop's managed files. The installer replaces an existing
regular `nana.exe` and leaves PATH, profiles and settings alone.

To run the default installation in this session, use:

```powershell
$env:Path = "$env:LOCALAPPDATA\Programs\Nana\bin;$env:Path"
Get-Command nana
nana --version
```

For future sessions, add `%LOCALAPPDATA%\Programs\Nana\bin` to your user
PATH. See [Uninstall](#uninstall) for removal instructions.

### GitHub Releases

Download the archive for your system and `SHA256SUMS` from the
[latest release](https://github.com/mkhrfm/nana/releases/latest).

| System | Archive ending | Checksum command |
| --- | --- | --- |
| macOS (Apple Silicon) | `aarch64-apple-darwin.tar.gz` | `shasum -a 256 FILE` |
| Linux (x86-64, glibc) | `x86_64-unknown-linux-gnu.tar.gz` | `sha256sum FILE` |
| Linux (ARM64, glibc) | `aarch64-unknown-linux-gnu.tar.gz` | `sha256sum FILE` |
| Linux (x86-64, musl) | `x86_64-unknown-linux-musl.tar.gz` | `sha256sum FILE` |
| Linux (ARM64, musl) | `aarch64-unknown-linux-musl.tar.gz` | `sha256sum FILE` |
| Windows (x64) | `x86_64-pc-windows-msvc.zip` | `Get-FileHash FILE -Algorithm SHA256` in PowerShell |

Replace `FILE` with the downloaded filename. Compare the hash with the
matching entry in `SHA256SUMS` before extracting. If it differs, stop.
Open a terminal in the extracted folder and run `./nana --version` on
macOS or Linux, or `.\nana.exe --version` in PowerShell. Add that folder
to your `PATH` to run `nana` from other directories.

The macOS binary has no Developer ID signature or Apple notarization.
The Windows executable has no publisher signature. Gatekeeper or
SmartScreen may warn or block execution. If you prefer to build locally,
follow the instructions below.

## Uninstall

Close Nana and use the same method you used to install it. For Homebrew,
run `brew uninstall nana`. For Scoop, run `scoop uninstall nana`.

For the shell installer, run the following or use a saved copy with
`sh install.sh --uninstall`. Append `--prefix /your/prefix` for a custom prefix.

```sh
curl -fsSL https://raw.githubusercontent.com/mkhrfm/nana/main/install.sh | sh -s -- --uninstall
```

For the PowerShell installer, run the following or use a saved copy with
`.\install.ps1 -Uninstall`. Append `-InstallDir 'C:\your\bin'` for a custom
directory.

```powershell
& ([scriptblock]::Create((Invoke-RestMethod -Uri 'https://raw.githubusercontent.com/mkhrfm/nana/main/install.ps1'))) -Uninstall
```

Both installers record the executable's SHA-256 in `.nana-install.sha256`
beside the executable. Uninstall uses that local record without downloading
a release or running Nana. It removes only the matching executable and
record. A missing executable is a successful no-op. If the path contains
a symlink or junction, use the real directory path. Settings, themes,
recovery files and directories stay in place. Remove any PATH entry you
added solely for Nana yourself.

For older installations without a record or changed binaries, confirm
ownership and location before deleting anything manually. For standalone
copies at the default paths, use `rm "$HOME/.local/bin/nana"` or
`Remove-Item -LiteralPath "$env:LOCALAPPDATA\Programs\Nana\bin\nana.exe"`.
Remove the adjacent `.nana-install.sha256` too if it belongs to that copy.

## Build and run

On macOS or Linux, install Git, rustup, a C linker, and Make. Run these commands from the repository root. The project requires Rust 1.101.0 or later and pins 1.101.0 in [rust-toolchain.toml](rust-toolchain.toml).

```sh
cargo build --release --locked
./target/release/nana
```

To install Nana, run `make install`. The default destination is `~/.local/bin/nana`. With the installation directory on your `PATH`, you can open a file, disable saving, or read from a pipe.

```sh
nana notes.txt
nana --read-only notes.txt
git diff | nana
```

On Windows 11 x64, use Windows Terminal and a local NTFS volume. With a Rust build environment installed, run `cargo build --release --locked` and launch `target\release\nana.exe`. See [Windows tests and limitations](docs/windows-testing.md#windows-tests-over-ssh).

## Essential keys

| Action | Default keys |
| --- | --- |
| Save | Ctrl+S |
| Quit | Ctrl+Q |
| Browse commands | Press Ctrl+R, then Enter at the empty prompt |
| Inspect keybindings | Press Ctrl+R, type `keybindings`, then press Enter |

When you save an untitled document, Nana asks for a name. If your terminal intercepts a shortcut, see [Diagnosing terminal input](docs/terminal-key-diagnostics.md).

## Configuration and completion

Nana runs without a configuration file. Run `nana --init-config` to create any missing `config.toml` and `AGENTS.md` files in the configuration directory. The latter guides AI-assisted configuration edits. Run `nana --check-config` to validate your settings.

See the [configuration reference](docs/config-reference.md) for settings and examples.

## Privacy and recovery

By default, completion searches the current document locally. If you enable `openai-compatible`, a completion request sends up to **32 KiB of document text** to the server you configure, up to 24 KiB before the cursor and 8 KiB after it. The connection uses unencrypted HTTP. Use a trusted local endpoint and avoid sending confidential text.

In read-only sessions, Nana can still use [temporary disk storage](docs/bounded-storage.md) for edits. Saving and recovery file creation are disabled.

On some termination signals, Nana writes unsaved content to a recovery file alongside the document or to `nana.save` in the working directory. Check for [recovery files](docs/acceptance.md#recovery-on-termination) before sharing a directory.

## Documentation

- [Keybindings and commands](docs/keybindings.md)
- [UI themes](docs/ui-themes.md) and [syntax themes](docs/syntax-themes.md)
- [Working with large files](docs/bounded-storage.md)
- [Development and testing](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)
- [Reporting a vulnerability](SECURITY.md)

## License

Nana uses the [MIT License](LICENSE). See [third-party notices](THIRD-PARTY-NOTICES) and the [Crossterm license](vendor/crossterm/LICENSE) for bundled components.
