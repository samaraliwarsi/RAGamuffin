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
    Copy-Item 'README.md' $Destination -Force

    # The icon is stored as a PNG; wrap it in an ICO container for the shortcut.
    $png = [IO.File]::ReadAllBytes((Join-Path $root 'ui\icon.png'))
    $icoPath = Join-Path $Destination 'ragamuffin.ico'
    $stream = New-Object IO.MemoryStream
    $writer = New-Object IO.BinaryWriter($stream)
    $writer.Write([UInt16]0)      # reserved
    $writer.Write([UInt16]1)      # type: icon
    $writer.Write([UInt16]1)      # one image
    $writer.Write([byte]0)        # width 256
    $writer.Write([byte]0)        # height 256
    $writer.Write([byte]0)        # palette
    $writer.Write([byte]0)        # reserved
    $writer.Write([UInt16]1)      # planes
    $writer.Write([UInt16]32)     # bits per pixel
    $writer.Write([UInt32]$png.Length)
    $writer.Write([UInt32]22)     # offset of image data
    $writer.Write($png)
    $writer.Flush()
    [IO.File]::WriteAllBytes($icoPath, $stream.ToArray())

    if (-not $NoShortcuts) {
        $target = Join-Path $Destination 'ragamuffin.exe'
        $shell = New-Object -ComObject WScript.Shell
        foreach ($dir in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))) {
            if (-not $dir -or -not (Test-Path $dir)) { continue }
            $link = Join-Path $dir 'Ragamuffin.lnk'
            $shortcut = $shell.CreateShortcut($link)
            $shortcut.TargetPath = $target
            $shortcut.WorkingDirectory = $Destination
            $shortcut.IconLocation = $icoPath
            $shortcut.Description = 'Ragamuffin - local RAG for your vault'
            $shortcut.Save()
            Write-Output "shortcut: $link"
        }
    }

    Write-Output "installed: $Destination"
} finally {
    Pop-Location
}
