# Windows testing

See the [Windows file metadata acceptance criteria](acceptance.md#windows-file-metadata) and the [CI checks](ci.md#checking-a-pull-request).

## Windows tests over SSH

### Prepare the binaries

Build `nana.exe`, `nana-tests.exe`, and `conpty.exe` for Windows x64 from the same source. On a Mac with a MinGW build environment, run the following commands in the Nana repository.

```sh
cargo build --locked --release --target x86_64-pc-windows-gnu
cargo test --locked --release --target x86_64-pc-windows-gnu --no-run
```

Use the executable paths printed by the second command for `src/main.rs` and `tests/conpty.rs`. Older hashed binaries may still be present. Copy the two outputs alongside `nana.exe` as `nana-tests.exe` and `conpty.exe`, respectively.

Verify the host key and configure noninteractive public key authentication. The default binary directory is `target/x86_64-pc-windows-gnu/release`. Set `WINDOWS_ARTIFACT_DIR` to override it.

```sh
make verify-windows WINDOWS_TEST_HOST=user@windows-host
```

### Inspect the results

Each run creates a unique working directory under the Windows SSH account, transfers the executables, and uses a private `APPDATA` directory inside it for configuration. The Windows working directory and logs under `target/windows-verification/` on the Mac remain available for inspection.

The runner generates and checks configuration, exercises ConPTY, and runs Rust unit tests. The required `appdata_config` case generates configuration in a separate temporary `APPDATA`, checks that generation preserves edited `config.toml` and `AGENTS.md` files, and verifies the Ctrl+F binding from saved output after startup without `--config`. The run fails if `conpty.exe` lacks this case.

Each ConPTY case has its own console and a 90-second timeout. The SSH log records case names and outcomes. For failure details, rerun the case from the same directory in Windows Terminal, for example `./conpty.exe --exact editing --nocapture`. Verify IME behavior and on-screen rendering in Windows Terminal separately, and check CI for the target commit.

### NTFS

Use Windows PowerShell and `icacls.exe` with `TEMP` on local NTFS. All six storage cases must be present and enabled for `make verify-windows` to pass. To check the metadata preservation methods and scratch file cleanup independently, run this command in the Windows test directory.

```powershell
.\nana-tests.exe ntfs_tests scratch_is_deleted_after_forced_exit --nocapture --test-threads=1
```

### Clipboard isolation

`make verify-windows` runs this test in a dedicated process before the regular Rust tests.

```powershell
.\nana-tests.exe --ignored --exact clipboard::windows::tests::isolated_roundtrip
```

The test requires permission to create a window station. If creation fails, the test fails without accessing the existing clipboard. The regular Rust suite skips `isolated_roundtrip` because it runs separately and `sleeping_child` because it serves as a timeout fixture.

## Installer and Scoop

Build with `cargo build --locked` on Windows x64. From the repository root,
run the following in Windows PowerShell 5.1 and PowerShell 7:

```powershell
.\tests\windows_installer.ps1 -Binary .\target\debug\nana.exe
```

The Windows CI job runs both shells with a temporary ZIP, simulated downloads
and an isolated installation directory. It also checks the Scoop manifest
against its update templates. Uninstall cases cover missing and mismatched
records, junctions, repeated removal and preservation of adjacent files.
This test does not run Scoop itself.
For a live smoke test in a disposable Windows account with Scoop and Git,
follow the README's bucket instructions after the manifest reaches main.
Check `scoop info nana`, `Get-Command nana` and `nana --version` against the
manifest, then uninstall Nana and remove the test bucket.
