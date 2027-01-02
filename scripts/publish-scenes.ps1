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

    $doc = Get-Content -LiteralPath $catalogPath -Raw -Encoding UTF8 | ConvertFrom-Json
    if (($doc.scenes.id -join ',') -cne 'mountain,lighthouse-coast,alpine-meadow,forbidden-city-corner-tower') {
        throw 'Expected four distinct official scene IDs in library order.'
    }
    $stage = [IO.Directory]::CreateTempSubdirectory('atmosphere-scenes-').FullName
    try {
        $assets = @()
        foreach ($item in $doc.scenes) {
            $sid = $item.id
            $pkg = Join-Path $root "assets/scenes/$sid.atmos"
            $preview = Join-Path $root "assets/scenes/previews/$sid.webp"
            if (!(Test-Path -LiteralPath $pkg -PathType Leaf) -or !(Test-Path -LiteralPath $preview -PathType Leaf)) {
                throw "Missing package or preview for $sid"
            }
            $bytes = [IO.File]::ReadAllBytes($pkg)
            $nl = [Array]::IndexOf($bytes, [byte]10, 4)
            if ($nl -lt 5 -or $nl -gt 65536) { throw "Bad header for $sid" }
            $header = [Text.Encoding]::UTF8.GetString($bytes, 4, $nl - 4) | ConvertFrom-Json
            $base = "https://github.com/$Repo/releases/download/$Tag/$sid"
            if ($header.id -cne $sid -or $header.name -cne $item.name -or $header.version -ne $item.version -or
                $bytes.Length -ne $item.size -or (Get-FileHash -LiteralPath $pkg).Hash -ne $item.sha256 -or
                $item.url -cne "$base.atmos" -or $item.preview_url -cne "$base-preview.webp") {
                throw "Catalog does not match package for $sid"
            }
            $previewUpload = Join-Path $stage "$sid-preview.webp"
            Copy-Item -LiteralPath $preview -Destination $previewUpload
            $assets += $pkg, $previewUpload
        }
        $catalogUpload = Join-Path $stage 'scenes-catalog.json'
        Copy-Item -LiteralPath $catalogPath -Destination $catalogUpload
        Write-Host "Prepared assets for release '$Tag':"
        ($assets + $catalogUpload) | ForEach-Object { Write-Host "  - $(Split-Path -Leaf $_)" }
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
                --notes '可在 Atmosphere Desktop 壁纸库中下载山谷林海、灯塔海岸、雪山草甸和故宫角楼。官方场景单独分发，使用条件见仓库 README。' `
                --latest=false `
                @assets
            if ($LASTEXITCODE -ne 0) { throw 'gh release create failed.' }
        } else {
            & gh release upload $Tag --repo $Repo --clobber @assets
            if ($LASTEXITCODE -ne 0) { throw 'gh release upload failed.' }
        }
        & gh release upload $Tag --repo $Repo --clobber $catalogUpload
        if ($LASTEXITCODE -ne 0) { throw 'Catalog publication failed.' }
        Write-Host "Published official scene packs to $Repo release '$Tag'."
    } finally {
        if ((Split-Path -Parent $stage) -eq [IO.Path]::GetTempPath().TrimEnd('\')) {
            Remove-Item -LiteralPath $stage -Recurse -Force
        }
    }
} finally {
    Pop-Location
}
