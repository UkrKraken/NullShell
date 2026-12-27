[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Use Windows with the MSVC toolchain and Windows SDK.' }

Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $target = 'x86_64-pc-windows-msvc'
    cargo fmt --all -- --check
    if ($LASTEXITCODE -ne 0) { throw 'Formatting failed.' }
    cargo check --locked --workspace --target $target
    if ($LASTEXITCODE -ne 0) { throw 'Check failed.' }
    cargo test --locked --workspace --target $target
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed.' }
    cargo clippy --locked --workspace --all-targets --target $target -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'Clippy failed.' }
    cargo build --locked --release --target $target
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
} finally {
    Pop-Location
}
