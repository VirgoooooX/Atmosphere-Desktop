#requires -Version 7.4
param(
    [string]$Version = '',
    [string]$OutDir = 'dist',
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    if (-not $Version) {
        $Version = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
    }
    $tag = if ($Version.StartsWith('v')) { $Version } else { "v$Version" }
    $ver = $tag.TrimStart('v')

    if (-not $SkipBuild) {
        & "$root/scripts/prepare.ps1"
        cargo build --release --locked
        if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed.' }
    }

    $exe = Join-Path $root 'target\release\Atmosphere.exe'
    if (-not (Test-Path $exe)) { throw "Missing release binary: $exe" }

    $outPath = Join-Path $root $OutDir
    New-Item -ItemType Directory -Force -Path $outPath | Out-Null

    # 1. Portable ZIP (Atmosphere.exe + empty scenes/ directory)
    $stage = Join-Path $outPath "portable-stage-$tag"
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Force -Path (Join-Path $stage 'scenes') | Out-Null
    Copy-Item $exe (Join-Path $stage 'Atmosphere.exe')
    $portableName = "Atmosphere-$tag-windows-x64-portable.zip"
    $portablePath = Join-Path $outPath $portableName
    if (Test-Path $portablePath) { Remove-Item -Force $portablePath }
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $portablePath -CompressionLevel Optimal
    Remove-Item -Recurse -Force $stage
    "$((Get-FileHash $portablePath -Algorithm SHA256).Hash)  $portableName" |
        Set-Content "$portablePath.sha256" -Encoding ascii
    Write-Host "Created portable archive: $portablePath"

    # 2. Inno Setup installer (allows choosing install drive/dir; creates {app}\scenes\)
    $iscc = @(
        (Get-Command ISCC.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
        'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
        'C:\Program Files\Inno Setup 6\ISCC.exe',
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
    ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1

    if (-not $iscc) {
        Write-Warning 'Inno Setup (ISCC.exe) not found. Install via: winget install JRSoftware.InnoSetup'
        return
    }

    $setupBase = "Atmosphere-$tag-windows-x64-setup"
    & $iscc `
        "/DAppVersion=$ver" `
        "/DAppExePath=$exe" `
        "/DOutputDir=$outPath" `
        "/DOutputBaseFilename=$setupBase" `
        (Join-Path $root 'scripts\installer.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup compilation failed.' }

    $setupName = "$setupBase.exe"
    $setupPath = Join-Path $outPath $setupName
    "$((Get-FileHash $setupPath -Algorithm SHA256).Hash)  $setupName" |
        Set-Content "$setupPath.sha256" -Encoding ascii
    Write-Host "Created installer: $setupPath"
} finally {
    Pop-Location
}
