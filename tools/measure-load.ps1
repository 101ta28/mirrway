# Measure the already running app and its direct receiver child. No launch,
# capture, file export, device metadata or system-wide CPU/GPU totals.
[CmdletBinding(DefaultParameterSetName='Receiving')]
param(
    [Parameter(ParameterSetName='Receiving')][int]$AppId,
    [Parameter(Mandatory,ParameterSetName='Idle')][Diagnostics.Process]$IdleProcess,
    [ValidateRange(4,300)][int]$Seconds=8
)
$ErrorActionPreference = 'Stop'
if ($PSCmdlet.ParameterSetName -eq 'Idle') {
    $processes = @($IdleProcess)
    $roles = @('app')
} else {
    $apps = @(Get-Process -Name mirrway -ErrorAction SilentlyContinue |
        Where-Object { !$AppId -or $_.Id -eq $AppId })
    if ($apps.Count -ne 1) {throw 'Select one running mirrway.exe with -AppId'}
    $children = @(Get-CimInstance Win32_Process -Property Name,ProcessId,ParentProcessId -Filter (
        "ParentProcessId=$($apps[0].Id) AND (Name='uxplay.exe' OR Name='mirrway-usb.exe')"
    ))
    if ($children.Count -ne 1) {throw 'Start one receiver in mirrway before sampling'}
    $child = Get-Process -Id $children[0].ProcessId
    if ($child.ProcessName + '.exe' -ne $children[0].Name) {throw 'Receiver changed before sampling'}
    $processes = @($apps[0],$child)
    $receiver = if ($child.ProcessName -eq 'uxplay') {'AirPlay'} else {'USB'}
    $roles = @('app',$receiver)
}
$before = @($processes | ForEach-Object { $_.Refresh(); $_.TotalProcessorTime })
$watch = [Diagnostics.Stopwatch]::StartNew()
# Different GPU engines may run concurrently. Keep the highest individual
# sample per PID, without summing over engines, adapters or processes.
$paths = @($processes | ForEach-Object { "\GPU Engine(pid_$($_.Id)_*)\Utilization Percentage" })
$samples = @()
try {
    $samples = @(Get-Counter -Counter $paths -SampleInterval 1 -MaxSamples ($Seconds-2) -ErrorAction SilentlyContinue |
        ForEach-Object CounterSamples | Where-Object { $_.Status -in 0,1 })
} catch {
    # Optional counters can be unavailable, for example on headless systems.
}
$remaining = $Seconds*1000 - $watch.ElapsedMilliseconds
if ($remaining -gt 0) {Start-Sleep -Milliseconds $remaining}
foreach ($proc in $processes) {
    $proc.Refresh()
    if ($proc.HasExited) {throw 'A measured process exited during the sample window'}
}
$elapsed = $watch.Elapsed.TotalSeconds
$after = @($processes | ForEach-Object { $_.TotalProcessorTime })
for ($i=0; $i -lt $processes.Count; ++$i) {
    $proc = $processes[$i]
    $engine = @($samples | Where-Object { $_.InstanceName -like "pid_$($proc.Id)_*" })
    $gpu = 'N/A'
    if ($engine.Count) {
        $peak = ($engine | Measure-Object -Property CookedValue -Maximum).Maximum
        $gpu = '{0:F2}%' -f $peak
    }
    $cpu = ($after[$i]-$before[$i]).TotalSeconds/$elapsed/[Environment]::ProcessorCount*100
    [PSCustomObject]@{
        role = $roles[$i]
        seconds = [math]::Round($elapsed,2)
        cpu = '{0:F2}%' -f $cpu
        working_set = '{0:F1}MiB' -f ($proc.WorkingSet64/1MB)
        peak_gpu_engine = $gpu
        gpu_samples = $engine.Count
    }
}
