# Builds the Windows package, on Windows: target\packaging\GMK87-configurator-<version>-windows-x64.zip
#
# The zip holds one program file that needs nothing installed beside it (the C runtime is
# linked in). It is not signed, so Windows SmartScreen warns the first time it is run.
# Everything this script writes stays under target\.
$ErrorActionPreference = 'Stop'

$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.*)"$' | Select-Object -First 1).Matches[0].Groups[1].Value
$out = Join-Path $root 'target\packaging'

$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --manifest-path (Join-Path $root 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

New-Item -ItemType Directory -Force -Path $out | Out-Null
$program = Join-Path $out 'GMK87-configurator.exe'
Copy-Item (Join-Path $root 'target\release\gmk87-asset-editor.exe') $program -Force
$package = Join-Path $out "GMK87-configurator-$version-windows-x64.zip"
Compress-Archive -Path $program -DestinationPath $package -Force
Write-Output $package
