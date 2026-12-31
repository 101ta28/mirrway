# Synthetic numbers only. Never interpret this as device performance.
$ErrorActionPreference = 'Stop'
$script = Join-Path $PSScriptRoot 'measure-sync.ps1'
$csv = [IO.Path]::GetTempFileName()
$options = @{LiteralPath=$csv;Encoding='utf8'}
if ($PSVersionTable.PSVersion.Major -lt 6) {$options.NoTypeInformation = $true}
function Test-RejectedTimingRows($Rows) {
    $Rows | Export-Csv @options
    try { $null = & $script -Path $csv -Source USB -CaptureFps 240 }
    catch { return }
    throw 'Invalid timing data accepted'
}
try {
    $rows = 1..30 | ForEach-Object {
        $frame = $_*240
        $preview = $frame+31-$_
        [PSCustomObject]@{pulse=$_;device_frame=$frame;preview_frame=$preview;audio_frame=$preview-$_/2}
    }
    $rows | Export-Csv @options
    $r = & $script -Path $csv -Source USB -CaptureFps 240
    if ($r.video_p50_ms -ne '62.50' -or $r.video_p95_ms -ne '120.83' -or
        $r.abs_av_p50_ms -ne '31.25' -or $r.abs_av_p95_ms -ne '60.42' -or
        $r.video_p95_target_ms -ne 120) { throw 'Incorrect timing percentiles' }

    $rows[1].audio_frame = ''
    $rows | Export-Csv @options
    $r = & $script -Path $csv -Source AirPlay -CaptureFps 240
    if ($r.abs_av_p95_ms -ne 'N/A' -or $r.audio_samples -ne 29 -or
        $r.video_p95_target_ms -ne 250) { throw 'Invalid incomplete audio result' }
    Test-RejectedTimingRows $rows[0..28]
    $rows[1].pulse = 1
    Test-RejectedTimingRows $rows
    $rows[1].pulse = 2
    foreach ($invalid in -10,480,719) {
        $rows[2].preview_frame = $invalid
        Test-RejectedTimingRows $rows
    }
    $rows[2].preview_frame = 741
    $rows[2].audio_frame = 'NaN'
    Test-RejectedTimingRows $rows
    Write-Output 'PASS: video and audio percentiles, missing audio and invalid samples'
} finally {
    Remove-Item -LiteralPath $csv
}
