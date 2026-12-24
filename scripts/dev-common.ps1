#requires -Version 7.4
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path $PSScriptRoot
$run = Join-Path $root '.run'
$record = Join-Path $run 'desktop.json'
$exe = Join-Path $root 'target\debug\Atmosphere.exe'
$log = Join-Path $run 'logs\desktop.log'

function Get-DesktopDevProcess {
    if (!(Test-Path -LiteralPath $record)) { return }
    $info = Get-Content -Raw -LiteralPath $record | ConvertFrom-Json
    $process = Get-Process -Id $info.pid -ErrorAction SilentlyContinue
    if ($process -and $process.StartTime.ToUniversalTime().Ticks -eq $info.started -and
        $process.Path -eq $exe -and $info.root -eq $root) {
        return $process
    }
    Remove-Item -LiteralPath $record
}

function Initialize-CargoPath {
    if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {
        $env:Path = "$HOME\.cargo\bin;$env:Path"
    }
}
