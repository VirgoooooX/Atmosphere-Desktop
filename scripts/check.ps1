#requires -Version 7.4
. "$PSScriptRoot/dev-common.ps1"
Initialize-CargoPath
Push-Location -LiteralPath $root
try {
    & "$root/scripts/prepare.ps1" -Tests
    $version = (cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json).packages[0].version
    cargo test --locked --target-dir target
    cargo build --locked --release --target-dir target
    if ((& ./target/release/Atmosphere.exe --version | Out-String).Trim() -cne "Atmosphere Desktop $version") {
        throw 'Executable version mismatch'
    }
    $pe = (Get-Item ./target/release/Atmosphere.exe).VersionInfo
    if ($pe.FileVersion -cne $version -or $pe.ProductVersion -cne $version) {
        throw 'PE resource version mismatch'
    }
} finally { Pop-Location }
