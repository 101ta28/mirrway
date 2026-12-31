# P50 and P95 from one continuous recording of the 30 reference pulses.
# All positions, including audio, use the same camera timeline in frames.
param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory)][ValidateSet('AirPlay','USB')][string]$Source,
    [Parameter(Mandatory)][ValidateRange(1,100000)][decimal]$CaptureFps
)
$ErrorActionPreference = 'Stop'
$rows = @(Import-Csv -LiteralPath $Path -Encoding UTF8)
if ($rows.Count -ne 30) {throw 'Expected one complete run with 30 pulses'}
if (($rows[0].PSObject.Properties.Name -join ',') -cne 'pulse,device_frame,preview_frame,audio_frame') {
    throw 'Expected columns: pulse,device_frame,preview_frame,audio_frame'
}

function Read-FramePosition([string]$Value) {
    if ($Value -notmatch '^[0-9]+(\.[0-9]+)?$') {throw 'Expected a non-negative frame index'}
    [decimal]::Parse($Value, [Globalization.CultureInfo]::InvariantCulture)
}
function Get-RankValue($Sorted, [int]$Percent) {
    if ($Sorted.Count -ne 30) {return 'N/A'}
    $index = [int][math]::Ceiling($Sorted.Count*$Percent/100) - 1
    $Sorted[$index].ToString('F2', [Globalization.CultureInfo]::InvariantCulture)
}

$latency = @()
$offset = @()
$lastDevice = $lastPreview = $lastAudio = -1
foreach ($row in $rows) {
    $pulse = $latency.Count + 1
    if ($row.pulse -cne [string]$pulse) {throw "Missing or out-of-order pulse $pulse"}
    $device = Read-FramePosition $row.device_frame
    $preview = Read-FramePosition $row.preview_frame
    if ($device -le $lastDevice -or $preview -le $lastPreview -or $preview -lt $device) {
        throw "Check the two display markers for pulse $pulse"
    }
    $latency += ($preview - $device) * 1000 / $CaptureFps
    $lastDevice,$lastPreview = $device,$preview
    if ($row.audio_frame -ne '' -and $null -ne $row.audio_frame) {
        $audio = Read-FramePosition $row.audio_frame
        if ($audio -le $lastAudio) {throw "Check the audio marker for pulse $pulse"}
        $offset += [math]::Abs($audio - $preview) * 1000 / $CaptureFps
        $lastAudio = $audio
    }
}

$latency = @($latency | Sort-Object)
$offset = @($offset | Sort-Object)
[PSCustomObject]@{
    source = $Source
    capture_fps = $CaptureFps
    video_samples = $latency.Count
    video_p50_ms = Get-RankValue $latency 50
    video_p95_ms = Get-RankValue $latency 95
    video_p95_target_ms = if ($Source -eq 'USB') {120} else {250}
    audio_samples = $offset.Count
    abs_av_p50_ms = Get-RankValue $offset 50
    abs_av_p95_ms = Get-RankValue $offset 95
    abs_av_p95_target_ms = 80
}
