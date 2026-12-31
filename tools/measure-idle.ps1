param([string]$Exe = "$PSScriptRoot/../target/release/mirrway.exe")
$ErrorActionPreference = 'Stop'
# Launch only the normal GPUI windows. Do not open a console for the helper.
$start = [Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Exe).Path, '--idle-smoke')
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardOutput = $true
$process = [Diagnostics.Process]::Start($start)
try {
    Start-Sleep -Seconds 2
    $process.Refresh()
    if ($process.HasExited) { throw 'Idle test exited during startup' }
    $load = & "$PSScriptRoot/measure-load.ps1" -IdleProcess $process -Seconds 8
    if (!$process.WaitForExit(15000) -or $process.ExitCode -ne 0) {
        throw "Idle test did not complete (exit $($process.ExitCode))"
    }
    $startup = $process.StandardOutput.ReadToEnd().Trim()
    if ($startup -notmatch '^windows_open_ms=\d+$') {throw 'Missing window startup measurement'}
    Write-Output $startup
    Write-Output "idle_cpu=$($load.cpu) working_set=$($load.working_set) peak_gpu_engine=$($load.peak_gpu_engine) gpu_samples=$($load.gpu_samples)"
} finally { $process.Dispose() }
