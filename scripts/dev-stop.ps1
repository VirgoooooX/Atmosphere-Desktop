. "$PSScriptRoot/dev-common.ps1"
$process = Get-DesktopDevProcess
if (!$process) { 'Development process already stopped.'; return }
$process.Kill()
if (!$process.WaitForExit(5000)) { throw 'Development process did not exit.' }
Remove-Item -LiteralPath $record
"Stopped development PID $($process.Id)"
