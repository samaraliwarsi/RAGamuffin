$ErrorActionPreference = "Stop"

try {
    Invoke-RestMethod -Uri "http://127.0.0.1:11434/api/tags" -TimeoutSec 5 | Out-Null
} catch {
    Write-Error "Ollama is not reachable at 127.0.0.1:11434. Start it, then rerun."
    exit 1
}

$app = Join-Path $PSScriptRoot "..\app"
if (-not $env:CARGO_HOME -and (Test-Path "D:\cargo")) {
    $env:CARGO_HOME = "D:\cargo"
}
if (-not $env:RUSTUP_HOME -and (Test-Path "D:\rust")) {
    $env:RUSTUP_HOME = "D:\rust"
}
$cargo = if (Get-Command cargo -ErrorAction SilentlyContinue) {
    "cargo"
} else {
    "D:\cargo\bin\cargo.exe"
}
Push-Location $app
try {
    & $cargo run --quiet --example model_eval -- (Join-Path $PSScriptRoot "story.json")
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
