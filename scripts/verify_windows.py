"""Run prebuilt Nana binaries over SSH and retain the combined log."""

import argparse
import base64
from pathlib import Path
import subprocess
import uuid


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", help="SSH hostname, alias, or user@host")
    parser.add_argument("artifacts", type=Path)
    args = parser.parse_args()
    if not args.host or args.host.startswith("-") or not all(
        char.isascii() and (char.isalnum() or char in "@._-") for char in args.host
    ):
        parser.error("use an SSH alias or user@hostname")
    binaries = [args.artifacts.resolve() / name for name in ("nana.exe", "nana-tests.exe", "conpty.exe")]
    for binary in binaries:
        if not binary.is_file():
            parser.error(f"missing {binary}")

    directory = "nana-verify-" + uuid.uuid4().hex
    log_path = Path("target/windows-verification") / (directory + ".log")
    log_path.parent.mkdir(parents=True, exist_ok=True)
    options = [
        "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes",
        "-o", "ConnectTimeout=10", "-o", "ForwardAgent=no",
    ]

    def powershell(script):
        encoded = base64.b64encode(script.encode("utf-16le")).decode("ascii")
        return ["ssh", *options, args.host,
                f"powershell.exe -NoProfile -NonInteractive -EncodedCommand {encoded}"]

    commands = [
        powershell(f"$ErrorActionPreference='Stop'; New-Item -ItemType Directory '{directory}'"),
        ["scp", *options, *map(str, binaries), f"{args.host}:{directory}/"],
        powershell(fr"""
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath '{directory}'
$env:HOME = $null
$env:XDG_CONFIG_HOME = $null
$env:APPDATA = Join-Path (Get-Location).Path 'appdata'
& .\nana.exe --version
if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}
& .\nana.exe --init-config
if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}
foreach ($name in 'config.toml', 'AGENTS.md') {{
    if (!(Test-Path -LiteralPath (Join-Path $env:APPDATA "nana/$name") -PathType Leaf)) {{
        throw "Missing generated file: $name"
    }}
}}
& .\nana.exe --check-config
if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}
# A separate console keeps SSH's redirected stdout out of the editor.
$cases = & .\conpty.exe --list --format terse --skip send_break
if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}
$tests = @($cases | Where-Object {{ $_ -match '^[a-zA-Z0-9_:]+: test$' }})
foreach ($required in 'appdata_config', 'editing', 'search_replace', 'resize', 'break_collision', 'break_clean', 'break_read_only', 'break_untitled', 'break_failure', 'ssh_clipboard_refusal') {{
    if ($tests -notcontains "$($required): test") {{ throw "Missing ConPTY test $required" }}
}}
foreach ($line in $tests) {{
    $case = $line -replace ': test$', ''
    Write-Output "ConPTY $case"
    $proc = Start-Process .\conpty.exe -ArgumentList '--exact', $case, '--nocapture' -PassThru
    if (!$proc.WaitForExit(90000)) {{
        $proc.Kill()
        throw "ConPTY timeout: $case"
    }}
    if ($proc.ExitCode -ne 0) {{ throw "ConPTY failed: $case" }}
    Write-Output "ConPTY $case passed"
}}
$storage = & .\nana-tests.exe --list --format terse
if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}
$isolated = 'clipboard::windows::tests::isolated_roundtrip'
$listed = & .\nana-tests.exe --ignored --list --format terse
if ($LASTEXITCODE -ne 0 -or $listed -notcontains "$($isolated): test") {{ throw "Missing isolated clipboard test" }}
$requiredStorage = @('platform::win_files::tests::scratch_is_deleted_after_forced_exit')
foreach ($case in 'explicit_allow_and_deny_entries', 'explicit_integrity_label', 'multiple_streams_survive_refusal_and_save_as', 'partial_write_and_sync_failure_allow_retry', 'final_check_rejects_replacement_and_claimed_new_name') {{
    $requiredStorage += "document::save::ntfs_tests::$case"
}}
foreach ($case in $requiredStorage) {{
    if ($storage -notcontains "$($case): test" -or $listed -contains "$($case): test") {{ throw "Missing or ignored NTFS test $case" }}
}}
& .\nana-tests.exe --ignored --exact $isolated
if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}
& .\nana-tests.exe
exit $LASTEXITCODE
"""),
    ]
    print(f"Log: {log_path}\nWindows work directory: {directory}", flush=True)
    with log_path.open("wb") as log:
        for command in commands:
            with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as child:
                for line in child.stdout:
                    log.write(line)
                    print(line.decode("utf-8", errors="replace").rstrip(), flush=True)
                if status := child.wait():
                    return status
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
