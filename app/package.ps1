# Builds the release binaries and produces a portable Windows zip.
#
#   .\package.ps1
#
# Output: ..\dist\Ragamuffin-<version>-win64.zip
param(
    [string]$OutDir = ""
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not $OutDir) { $OutDir = Join-Path (Split-Path -Parent $root) 'dist' }

$cargo = if (Get-Command cargo -ErrorAction SilentlyContinue) { 'cargo' } else { 'D:\cargo\bin\cargo.exe' }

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
} finally {
    Pop-Location
}
