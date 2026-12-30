#requires -Version 7.4
param(
    [string]$Repo = 'VirgoooooX/Atmosphere-Desktop',
    [string]$Tag = 'scenes',
    [switch]$DryRun
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    $catalogPath = Join-Path $root 'assets\scenes\official-catalog.json'
    if (-not (Test-Path $catalogPath)) {
        throw "Catalog file not found: $catalogPath"
    }

    # Refresh size, version, and SHA-256 from local .atmos packages before uploading.
    python -X utf8 -c "
import hashlib, json
from pathlib import Path

p = Path(r'$catalogPath')
doc = json.loads(p.read_text(encoding='utf-8'))
for item in doc.get('scenes', []):
    sid = item['id']
    pkg = Path('assets/scenes') / f'{sid}.atmos'
    if not pkg.is_file():
        raise FileNotFoundError(pkg)
    data = pkg.read_bytes()
    nl = data.index(b'\n')
    m = json.loads(data[4:nl].decode('utf-8'))
    item['name'] = m['name']
    item['version'] = m['version']
    item['size'] = len(data)
    item['sha256'] = hashlib.sha256(data).hexdigest()
    item['url'] = f'https://github.com/$Repo/releases/download/$Tag/{sid}.atmos'
    preview = Path('assets/scenes/previews') / f'{sid}.webp'
    if preview.is_file():
        item['preview_url'] = f'https://github.com/$Repo/releases/download/$Tag/{sid}-preview.webp'
p.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
"
    if ($LASTEXITCODE -ne 0) { throw 'Failed to refresh official-catalog.json.' }

    $doc = Get-Content $catalogPath -Raw -Encoding UTF8 | ConvertFrom-Json
    $stage = Join-Path $env:TEMP "atmosphere-scenes-upload-$PID"
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Force -Path $stage | Out-Null

    try {
        # The player embeds mountain. Only the other scenes appear in the online catalog.
        $assets = @(Join-Path $root 'assets/scenes/mountain.atmos')
        if (!(Test-Path -LiteralPath $assets[0])) { throw 'Missing mountain.atmos' }
        $catalogUpload = Join-Path $stage 'scenes-catalog.json'
        Copy-Item $catalogPath $catalogUpload
        $assets += $catalogUpload

        foreach ($item in $doc.scenes) {
            $sid = $item.id
            $pkg = Join-Path $root "assets\scenes\$sid.atmos"
            if (Test-Path $pkg) {
                $assets += $pkg
            } else {
                Write-Warning "Local package not found (skipping upload): $pkg"
            }
            $preview = Join-Path $root "assets\scenes\previews\$sid.webp"
            if (Test-Path $preview) {
                $previewUpload = Join-Path $stage "$sid-preview.webp"
                Copy-Item $preview $previewUpload
                $assets += $previewUpload
            }
        }

        Write-Host "Prepared assets for release '$Tag':"
        $assets | ForEach-Object { Write-Host "  - $(Split-Path -Leaf $_)" }
        if ($DryRun) { return }

        $exists = $true
        $oldPref = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        & gh release view $Tag --repo $Repo *> $null
        if ($LASTEXITCODE -ne 0) { $exists = $false }
        $ErrorActionPreference = $oldPref

        if (-not $exists) {
            & gh release create $Tag `
                --repo $Repo `
                --title '官方场景' `
                --notes '可在 Atmosphere Desktop 壁纸库中下载灯塔海岸、雪山草甸和故宫角楼。山谷林海已内置，编译时使用 mountain.atmos。官方场景单独分发，使用条件见仓库 README。' `
                --latest=false `
                @assets
            if ($LASTEXITCODE -ne 0) { throw 'gh release create failed.' }
        } else {
            & gh release upload $Tag --repo $Repo --clobber @assets
            if ($LASTEXITCODE -ne 0) { throw 'gh release upload failed.' }
        }
        Write-Host "Published official scene packs to $Repo release '$Tag'."
    } finally {
        if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    }
} finally {
    Pop-Location
}
