#requires -Version 7.4
param([switch]$Tests, [switch]$SkipUI)
. "$PSScriptRoot/dev-common.ps1"

# Full scenes are fixtures only. Production embeds the catalog and WebP covers.
$packs = @{}
if ($Tests) {
    $catalog = Get-Content -LiteralPath "$root/assets/scenes/official-catalog.json" -Raw | ConvertFrom-Json
    foreach ($id in 'mountain', 'lighthouse-coast', 'alpine-meadow') {
        $packs[$id] = ($catalog.scenes | Where-Object id -eq $id).sha256
    }
}
foreach ($id in $packs.Keys) {
    $path = Join-Path $root "assets/scenes/$id.atmos"
    if (Test-Path -LiteralPath $path) {
        if ((Get-FileHash -LiteralPath $path).Hash -ne $packs[$id]) {
            throw "Unexpected SHA-256 for $path. Move the local file aside and retry."
        }
        continue
    }
    $temp = "$path.$PID.tmp"
    try {
        Invoke-WebRequest "https://github.com/VirgoooooX/Atmosphere-Desktop/releases/download/scenes/$id.atmos" -OutFile $temp
        if ((Get-FileHash -LiteralPath $temp).Hash -ne $packs[$id]) { throw "SHA-256 mismatch for $id" }
        Move-Item -LiteralPath $temp -Destination $path
    } finally {
        if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp }
    }
}

if ($SkipUI -and $Tests -and (Test-Path -LiteralPath "$root/ui/dist/index.html")) { return }
Push-Location -LiteralPath "$root/ui"
try {
    if (!(Test-Path -LiteralPath 'node_modules')) { npm ci }
    npm run build
} finally { Pop-Location }
