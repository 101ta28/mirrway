param([string]$Exe = "$PSScriptRoot/../target/release/mirrway.exe")
$ErrorActionPreference='Stop'
$process=Start-Process -FilePath (Resolve-Path $Exe).Path -ArgumentList '--idle-smoke' -NoNewWindow -PassThru
$null=$process.Handle
Start-Sleep -Seconds 2
$process.Refresh()
$before=$process.TotalProcessorTime
$watch=[Diagnostics.Stopwatch]::StartNew()
Start-Sleep -Seconds 8
$process.Refresh()
$cpu=($process.TotalProcessorTime-$before).TotalSeconds/$watch.Elapsed.TotalSeconds/[Environment]::ProcessorCount*100
$rss=$process.WorkingSet64/1MB
if (!$process.WaitForExit(15000) -or $process.ExitCode -ne 0) {throw "Idle test did not complete (exit $($process.ExitCode))"}
Write-Output ('idle_cpu={0:F2}% working_set={1:F1}MiB' -f $cpu,$rss)
