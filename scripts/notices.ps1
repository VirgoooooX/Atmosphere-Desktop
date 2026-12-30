#requires -Version 7.4
. "$PSScriptRoot/dev-common.ps1"
Initialize-CargoPath
Push-Location -LiteralPath $root
try {
    $packages = (cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json).packages
    $notices = foreach ($package in $packages) {
        if (!$package.source) { continue }
        $files = Get-ChildItem (Split-Path $package.manifest_path) -File | Where-Object Name -Match '^LICENSE([.-](MIT|UNICODE|md|txt))?(\.txt|\.md)?$'
        "=== $($package.name) $($package.version) · $($package.license) ==="
        if ($files) {
            foreach ($file in $files) { (Get-Content $file.FullName -Raw).Trim() -replace '[ \t]+(?=\r?\n)', '' }
        } elseif ($package.license -eq 'MIT') {
            "Licensed under the MIT License.`nRepository: $($package.repository)"
        } else {
            throw "Missing license for $($package.name)"
        }
    }
    $moon = @'
=== Lunar surface · CGI Moon Kit ===

NASA's Scientific Visualization Studio / Ernie Wright
LRO/LROC imagery courtesy of NASA/GSFC/Arizona State University.
https://svs.gsfc.nasa.gov/4720/
lroc_color_2k.jpg converted to a 512 x 256 grayscale texture (lroc.r8).
'@
    $uiNotices = @()
    foreach ($dep in @('@fluentui/react-components', '@fluentui/react-icons', 'react', 'react-dom')) {
        $dir = Join-Path "$root/ui/node_modules" $dep
        if (!(Test-Path -LiteralPath $dir)) { continue }
        $pkg = Get-Content (Join-Path $dir 'package.json') -Raw | ConvertFrom-Json
        $licenseFile = Get-ChildItem $dir -File | Where-Object Name -Match '^LICENSE(\.txt|\.md)?$' | Select-Object -First 1
        if ($licenseFile) {
            $uiNotices += "=== $($pkg.name) $($pkg.version) · $($pkg.license) ==="
            $uiNotices += (Get-Content $licenseFile.FullName -Raw).Trim() -replace '[ \t]+(?=\r?\n)', ''
        }
    }
    (@($moon) + $uiNotices + $notices -join "`n`n") | Set-Content docs/third-party.txt -Encoding utf8NoBOM
} finally { Pop-Location }
