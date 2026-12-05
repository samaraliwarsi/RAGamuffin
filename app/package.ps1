# Builds the release binaries, a portable Windows zip, and (when Inno Setup is available) a
# per-user setup.exe.
#
#   .\package.ps1
#
# Output: ..\dist\Ragamuffin-<version>-win64.zip
#         ..\dist\Ragamuffin-<version>-setup.exe
param(
    [string]$OutDir = ""
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not $OutDir) { $OutDir = Join-Path (Split-Path -Parent $root) 'dist' }

$cargo = if (Get-Command cargo -ErrorAction SilentlyContinue) { 'cargo' } else { 'D:\cargo\bin\cargo.exe' }

function Find-Iscc {
    if (Get-Command iscc -ErrorAction SilentlyContinue) { return (Get-Command iscc).Source }
    $candidates = @(
        'D:\Tools\InnoSetup\ISCC.exe',
        'C:\Program Files (x86)\Inno Setup 7\ISCC.exe',
        'C:\Program Files\Inno Setup 7\ISCC.exe',
        'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
        'C:\Program Files\Inno Setup 6\ISCC.exe',
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 7\ISCC.exe'),
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
    )
    return ($candidates | Where-Object { Test-Path $_ } | Select-Object -First 1)
}

Push-Location $root
try {
    & $cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

    $version = (Select-String -Path 'Cargo.toml' -Pattern '^version\s*=\s*"(.*)"').Matches[0].Groups[1].Value
    $stage = Join-Path $OutDir "Ragamuffin-$version"
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Path $stage -Force | Out-Null

    Copy-Item 'target\release\ragamuffin.exe' $stage
    Copy-Item 'target\release\ragamuffin-cli.exe' $stage
    Copy-Item 'README.md' (Join-Path $stage 'README.md')

    $zip = Join-Path $OutDir "Ragamuffin-$version-win64.zip"
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
    Remove-Item $stage -Recurse -Force
    Write-Output "packaged: $zip"

    $iscc = Find-Iscc
    if ($iscc) {
        New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
        # Match install.ps1: prefer D: when it exists, otherwise the per-user Programs folder.
        $defaultDir = if (Test-Path 'D:\') { 'D:\Apps\RAGamuffin' } else { '{autopf}\RAGamuffin' }
        & $iscc "/DAppVersion=$version" "/DOutputDir=$OutDir" "/DDefaultDir=$defaultDir" 'installer.iss'
        if ($LASTEXITCODE -ne 0) { throw "ISCC failed" }
        Write-Output "installer: $(Join-Path $OutDir "Ragamuffin-$version-setup.exe")"
    } else {
        Write-Warning "Inno Setup not found; skipping setup.exe. Install it with: choco install innosetup"
    }
} finally {
    Pop-Location
}
