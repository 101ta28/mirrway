# Generate the offline test signal for PRD NFR-02 to NFR-04. No capture or playback.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath "$PSScriptRoot/..").Path
$bin = Join-Path $root 'target/msys64/ucrt64/bin'
$ffmpeg = Join-Path $bin 'ffmpeg.exe'
$ffprobe = Join-Path $bin 'ffprobe.exe'
$dir = Join-Path $root 'target/av-test'
$movie = Join-Path $dir 'mirrway-720p60.mp4'
$font = (Resolve-Path -LiteralPath "$env:SystemRoot/Fonts/consola.ttf").Path.Replace('\','/').Replace(':','\:')
[IO.Directory]::CreateDirectory($dir) | Out-Null

# 32 s at 60 fps. From t=1 to t=30 the square lights for 6 frames
# and an 880 Hz tone starts on the same sample boundary (4800 samples).
$graph = [IO.File]::ReadAllText("$PSScriptRoot/av-test.ffgraph").Replace('FONT',$font) -replace '[\r\n]',''
& $ffmpeg -nostdin -hide_banner -v error -y -filter_complex $graph -map '[v]' -map '[a]' -c:v libx264 -threads:v 3 -crf 18 -preset veryfast -c:a aac -ac 2 -b:a 128k -movflags +faststart $movie
if ($LASTEXITCODE) { throw 'Failed to generate A/V signal' }

# Verify the encoded MP4 itself, including stream start times. Do not use
# this source check as evidence of display latency or receiver audio sync.
$info = & $ffprobe -v error -show_streams -of json $movie | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Failed to read the generated streams' }
$v,$a = $info.streams
if ($v.codec_name -ne 'h264' -or $a.codec_name -ne 'aac' -or $v.width -ne 1280 -or $v.height -ne 720 -or
    $v.avg_frame_rate -ne '60/1' -or $v.nb_frames -ne 1920 -or $a.sample_rate -ne 48000 -or
    [double]$v.start_time -ne 0 -or [double]$a.start_time -ne 0) { throw 'Unexpected stream format or start time' }
$marker = Join-Path $dir 'marker.gray'
$sound = Join-Path $dir 'tone.s16le'
& $ffmpeg -nostdin -hide_banner -v error -y -i $movie -an -vf 'crop=2:2:638:330,format=gray' -f rawvideo $marker -vn -ac 1 -ar 6000 -f s16le $sound
if ($LASTEXITCODE) { throw 'Failed to decode A/V signal' }
$gray = [IO.File]::ReadAllBytes($marker)
$pcm = [IO.File]::ReadAllBytes($sound)
if ($gray.Length -ne 1920*4 -or $pcm.Length -lt 1920*200) { throw 'Truncated A/V signal' }
for ($frame=0; $frame -lt 1920; $frame++) {
    $pulse = $frame -ge 60 -and $frame -lt 1806 -and ($frame % 60) -lt 6
    $light = $gray[4*$frame] -gt 180
    # Check the center of each video frame, excluding AAC transition edges.
    $tone = $false
    for ($sample=25; $sample -lt 75; $sample++) {
        if ([math]::Abs([int][BitConverter]::ToInt16($pcm, 200*$frame + 2*$sample)) -gt 500) {
            $tone = $true
            break
        }
    }
    if ($light -ne $pulse -or $tone -ne $pulse) { throw "A/V marker mismatch at frame $frame" }
}
$template = Join-Path $dir 'timing-template.csv'
if (!(Test-Path -LiteralPath $template)) {
    $lines = @('pulse,device_frame,preview_frame,audio_frame') + @(1..30 | ForEach-Object { "$_,,," })
    [IO.File]::WriteAllLines($template, [string[]]$lines)
}
Write-Output "PASS: 1920 frames, 30 synchronized markers at 60 fps. $movie"
