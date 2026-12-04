$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$candidates = @(
    (Join-Path $PSScriptRoot 'ruhi_backup.exe'),
    (Join-Path $repoRoot 'ruhi-settings\target\release\ruhi_backup.exe')
)
$exe = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $exe) {
    Write-Host '尚未編譯 ruhi_backup.exe，請先執行：cargo build --release --manifest-path ruhi-settings\Cargo.toml --bin ruhi_backup' -ForegroundColor Yellow
    exit 1
}
& $exe --repo $repoRoot @args
exit $LASTEXITCODE
