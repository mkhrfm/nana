#Requires -Version 5.1
[CmdletBinding()]
param(
    [ValidatePattern('\A[0-9]+\.[0-9]+\.[0-9]+\z')]
    [string]$Version,
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\Nana\bin')
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$arch = $env:PROCESSOR_ARCHITEW6432
if (!$arch) { $arch = $env:PROCESSOR_ARCHITECTURE }
if ($env:OS -ne 'Windows_NT' -or $arch -ne 'AMD64') {
    throw 'Nana requires Windows x64.'
}
if ($InstallDir -notmatch '^[a-zA-Z]:[\\/]') {
    throw 'InstallDir must be an absolute local Windows path.'
}

$releases = 'https://github.com/mkhrfm/nana/releases'
$source = if ($Version) { "download/v$Version" } else { 'latest/download' }
$dir = [IO.Directory]::CreateDirectory($InstallDir).FullName
$dest = [IO.Path]::Combine($dir, 'nana.exe')
$work = [IO.Path]::Combine($dir, [IO.Path]::GetRandomFileName())
$oldTls = [Net.ServicePointManager]::SecurityProtocol
try {
    [Net.ServicePointManager]::SecurityProtocol = $oldTls -bor [Net.SecurityProtocolType]::Tls12
    $null = [IO.Directory]::CreateDirectory($work)
    $sums = Join-Path $work 'SHA256SUMS'
    Invoke-WebRequest -UseBasicParsing -Uri "$releases/$source/SHA256SUMS" -OutFile $sums
    $pattern = '^([a-f0-9]{64})\s+\*?(nana-v([0-9]+\.[0-9]+\.[0-9]+)-x86_64-pc-windows-msvc)\.zip$'
    $entries = @(Select-String -LiteralPath $sums -Pattern $pattern -CaseSensitive)
    if ($entries.Count -ne 1) { throw 'Expected one Windows x64 checksum.' }
    $fields = $entries[0].Matches[0].Groups
    $expected = $fields[1].Value
    $name = $fields[2].Value
    $release = $fields[3].Value
    if ($Version -and $release -ne $Version) { throw 'Unexpected release version.' }

    $zip = Join-Path $work 'nana.zip'
    Invoke-WebRequest -UseBasicParsing -Uri "$releases/download/v$release/$name.zip" -OutFile $zip
    if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $expected) {
        throw 'SHA-256 mismatch.'
    }

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $exe = Join-Path $work 'nana.exe'
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $entry = $archive.GetEntry("$name/nana.exe")
        if (!$entry) { throw 'Missing nana.exe in release archive.' }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $exe)
    } finally {
        $archive.Dispose()
    }
    $reported = & $exe --version
    if ($LASTEXITCODE -ne 0 -or "$reported" -cne "nana $release") {
        throw 'Unexpected executable version.'
    }

    if (Test-Path -LiteralPath $dest) {
        $item = Get-Item -LiteralPath $dest -Force
        if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Refusing to replace $dest"
        }
        [IO.File]::Replace($exe, $dest, (Join-Path $work 'previous.exe'))
    } else {
        [IO.File]::Move($exe, $dest)
    }
    Write-Host "Installed nana $release at $dest"
    if (($env:Path -split ';') -notcontains $dir) {
        Write-Host "Add $dir to your user PATH to run nana from any directory."
    }
} finally {
    [Net.ServicePointManager]::SecurityProtocol = $oldTls
    if ([IO.Directory]::Exists($work)) { [IO.Directory]::Delete($work, $true) }
}
