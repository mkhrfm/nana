# Exercise install.ps1 against an offline release built from the local executable.
param([Parameter(Mandatory)][string]$Binary)
$ErrorActionPreference = 'Stop'
$binaryPath = (Resolve-Path -LiteralPath $Binary).Path
$versionText = & $binaryPath --version
if ($LASTEXITCODE -ne 0 -or $versionText -notmatch '^nana ([0-9.]+)$') { throw 'Bad test executable' }
$releaseVersion = $Matches[1]
$root = Split-Path $PSScriptRoot
$installer = Join-Path $root 'install.ps1'
$manifest = Get-Content -Raw -LiteralPath (Join-Path $root 'bucket/nana.json') | ConvertFrom-Json
$platform = $manifest.architecture.'64bit'
$template = $manifest.autoupdate.architecture.'64bit'
if ($platform.url -ne $template.url.Replace('$version', $manifest.version) -or
    $platform.extract_dir -ne $template.extract_dir.Replace('$version', $manifest.version) -or
    $platform.hash -cnotmatch '^[a-f0-9]{64}$' -or $manifest.bin -ne 'nana.exe') {
    throw 'Inconsistent Scoop manifest'
}

$testRoot = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName())
$installPath = Join-Path $testRoot 'test bin'
$installed = Join-Path $installPath 'nana.exe'
$sample = Join-Path $testRoot 'sample.zip'
$folder = "nana-v$releaseVersion-x86_64-pc-windows-msvc"
$base = 'https://github.com/mkhrfm/nana/releases'
$originalPath = $env:Path
$originalTls = [Net.ServicePointManager]::SecurityProtocol

function Invoke-WebRequest {
    param([switch]$UseBasicParsing, [string]$Uri, [string]$OutFile)
    if ($Uri -ceq "$base/$route/SHA256SUMS") {
        [IO.File]::WriteAllText($OutFile, $fixture)
    } elseif ($Uri -ceq "$base/download/v$releaseVersion/$folder.zip") {
        [IO.File]::Copy($sample, $OutFile)
    } else {
        throw "Unexpected URI $Uri"
    }
}

function Assert-Failure([string]$Message, [hashtable]$Options = @{}) {
    try {
        & $installer -InstallDir $installPath @Options
    } catch {
        if ($_.Exception.Message -notlike "*$Message*") { throw }
        if ([IO.File]::ReadAllText($installed) -cne 'keep') { throw 'Lost old executable' }
        return
    }
    throw "Expected $Message"
}

try {
    $null = [IO.Directory]::CreateDirectory($installPath)
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $output = [IO.Compression.ZipFile]::Open($sample, 'Create')
    try {
        $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($output, $binaryPath, "$folder/nana.exe")
    } finally {
        $output.Dispose()
    }
    $digest = (Get-FileHash -LiteralPath $sample).Hash.ToLowerInvariant()
    $line = "$digest  $folder.zip"
    $route = 'latest/download'
    $fixture = $line
    & $installer -InstallDir $installPath
    if ((& $installed --version) -cne $versionText) { throw 'Incorrect installation' }
    [IO.File]::WriteAllText($installed, 'keep')
    Assert-Failure 'Installed file changed' @{ Uninstall = $true }
    Assert-Failure 'cannot be used' @{ Uninstall = $true; Version = $releaseVersion }
    [IO.File]::Delete((Join-Path $installPath '.nana-install.sha256'))
    Assert-Failure 'No installer receipt' @{ Uninstall = $true }
    $fixture = ('0' * 64) + "  $folder.zip"
    Assert-Failure 'SHA-256 mismatch'
    $fixture = "$line`n$line"
    Assert-Failure 'Expected one Windows x64 checksum'
    $fixture = 'missing'
    Assert-Failure 'Expected one Windows x64 checksum'
    $fixture = $line
    $route = 'download/v0.0.1'
    Assert-Failure 'Unexpected release version' @{ Version = '0.0.1' }
    $route = "download/v$releaseVersion"
    & $installer -InstallDir $installPath -Version $releaseVersion
    if ((Get-FileHash $installed).Hash -ne (Get-FileHash $binaryPath).Hash) { throw 'Update failed' }
    $route = 'no-download'
    $other = Join-Path $installPath 'nana.save'
    [IO.File]::WriteAllText($other, 'keep')
    if ($env:OS -eq 'Windows_NT') {
        $aliasPath = Join-Path $testRoot 'junction'
        $null = New-Item -ItemType Junction -Path $aliasPath -Target $installPath
        try {
            & $installer -Uninstall -InstallDir $aliasPath
            throw 'Accepted junction'
        } catch {
            if ($_.Exception.Message -notlike '*Refusing reparse point*') { throw }
        } finally {
            [IO.Directory]::Delete($aliasPath)
        }
    }
    & $installer -InstallDir $installPath -Uninstall
    & $installer -InstallDir $installPath -Uninstall
    if ([IO.File]::Exists($installed) -or [IO.File]::Exists((Join-Path $installPath '.nana-install.sha256'))) {
        throw 'Incomplete uninstall'
    }
    if ([IO.File]::ReadAllText($other) -ne 'keep') { throw 'Lost adjacent file' }
    [IO.File]::Delete($other)
    $route = "download/v$releaseVersion"
    $null = [IO.Directory]::CreateDirectory($installed)
    try {
        & $installer -InstallDir $installPath -Version $releaseVersion
        throw 'Directory replaced'
    } catch {
        if ($_.Exception.Message -notlike '*Refusing to replace*') { throw }
    }
    if (@(Get-ChildItem -Force -LiteralPath $installPath).Count -ne 1) { throw 'Staging files remain' }
    if ($originalPath -cne $env:Path -or $originalTls -ne [Net.ServicePointManager]::SecurityProtocol) {
        throw 'Unexpected environment change'
    }
} finally {
    [IO.Directory]::Delete($testRoot, $true)
}
