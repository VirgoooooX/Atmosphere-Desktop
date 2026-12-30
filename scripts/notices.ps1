#requires -Version 7.4
. "$PSScriptRoot/dev-common.ps1"
Initialize-CargoPath
Push-Location -LiteralPath $root
try {
    $packages = (cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json).packages
    $notices = foreach ($package in $packages) {
        if (!$package.source) { continue }
        $files = Get-ChildItem (Split-Path $package.manifest_path) -File | Where-Object Name -Match '^LICENSE([.-](MIT|UNICODE|md|txt))?(\.txt|\.md)?$'
        if (!$files) { throw "Missing license for $($package.name)" }
        "=== $($package.name) $($package.version) · $($package.license) ==="
        foreach ($file in $files) { (Get-Content $file.FullName -Raw).Trim() -replace '[ \t]+(?=\r?\n)', '' }
    }
    $moon = @'
=== Lunar surface · CGI Moon Kit ===

NASA's Scientific Visualization Studio / Ernie Wright
LRO/LROC imagery courtesy of NASA/GSFC/Arizona State University.
https://svs.gsfc.nasa.gov/4720/
lroc_color_2k.jpg converted to a 512 x 256 grayscale texture (lroc.r8).
'@
    (@($moon) + $notices -join "`n`n") | Set-Content docs/third-party.txt -Encoding utf8NoBOM
} finally { Pop-Location }
