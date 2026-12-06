# Builds, installs to a stable folder, and creates Desktop + Start Menu shortcuts.
#
#   .\install.ps1
#   .\install.ps1 -Destination D:\Tools\Ragamuffin -NoShortcuts
param(
    [string]$Destination = "",
    [switch]$NoShortcuts
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$cargo = if (Get-Command cargo -ErrorAction SilentlyContinue) { 'cargo' } else { 'D:\cargo\bin\cargo.exe' }

# Keep the D: drive when it exists (the author's setup); otherwise use the standard
# per-user Programs folder.
if (-not $Destination) {
    $Destination = if (Test-Path 'D:\') {
        'D:\Apps\Ragamuffin'
    } else {
        Join-Path $env:LOCALAPPDATA 'Programs\Ragamuffin'
    }
}

# Windows paths are case-insensitive: "D:\Ragamuffin" is the repository. Refuse to install
# into or above it.
$repoRoot = Split-Path -Parent $root
$destFull = [IO.Path]::GetFullPath($Destination)
$repoFull = [IO.Path]::GetFullPath($repoRoot)
if ($destFull -ieq $repoFull -or $destFull.StartsWith($repoFull + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
    throw "Destination must be outside the repository: $Destination"
}

Push-Location $root
try {
    & $cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

    New-Item -ItemType Directory -Force $Destination | Out-Null
    Copy-Item 'target\release\ragamuffin.exe' $Destination -Force
    Copy-Item 'target\release\ragamuffin-cli.exe' $Destination -Force
    Remove-Item (Join-Path $Destination 'muffin.exe') -Force -ErrorAction SilentlyContinue
    Remove-Item (Join-Path $Destination 'muffin-cli.exe') -Force -ErrorAction SilentlyContinue
    Copy-Item 'README.md' $Destination -Force

    if (-not $NoShortcuts) {
        $target = Join-Path $Destination 'ragamuffin.exe'
        $shell = New-Object -ComObject WScript.Shell
        foreach ($dir in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))) {
            if (-not $dir -or -not (Test-Path $dir)) { continue }
            $link = Join-Path $dir 'Ragamuffin.lnk'
            $shortcut = $shell.CreateShortcut($link)
            $shortcut.TargetPath = $target
            $shortcut.WorkingDirectory = $Destination
            $shortcut.IconLocation = "$target,0"
            $shortcut.Description = 'Ragamuffin - local RAG for your vault'
            $shortcut.Save()
            Write-Output "shortcut: $link"
        }
    }

    Write-Output "installed: $Destination"
} finally {
    Pop-Location
}
