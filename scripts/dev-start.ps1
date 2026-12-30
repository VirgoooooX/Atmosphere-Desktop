. "$PSScriptRoot/dev-common.ps1"
$process = Get-DesktopDevProcess
if (!$process) {
    Initialize-CargoPath
    New-Item -ItemType Directory -Force -Path "$run/logs" | Out-Null
    Push-Location -LiteralPath $root
    try {
        & "$root/scripts/prepare.ps1"
        cargo build --locked --target-dir target
        $process = Start-Process -FilePath $exe -ArgumentList '--dev' -WorkingDirectory $root `
            -WindowStyle Hidden -PassThru -RedirectStandardOutput $log `
            -RedirectStandardError "$run/logs/desktop.err.log"
        if ($process.WaitForExit(500)) { throw "Startup failed. See $run/logs" }
        @{pid=$process.Id; started=$process.StartTime.ToUniversalTime().Ticks; root=$root} |
            ConvertTo-Json | Set-Content -LiteralPath $record
    } finally { Pop-Location }
}
"Development PID $($process.Id) · $log"
