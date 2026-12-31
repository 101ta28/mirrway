param([switch]$Media)
$ErrorActionPreference = "Stop"
$root = (Resolve-Path "$PSScriptRoot/../..").Path
$repo = Join-Path $root "target/UxPlay"
$revision = "026f9ba0a59d41002958e32f594c50d4be12c687"
if ((git -C $repo rev-parse HEAD) -ne $revision) { throw "Expected UxPlay $revision" }
$changes = git -C $repo status --porcelain --untracked-files=normal
if ($LASTEXITCODE -ne 0 -or $changes) { throw "Use a clean UxPlay checkout" }

$msys = Join-Path $root 'target/msys64'
$saved = @{}
'MSYSTEM', 'CHERE_INVOKING', 'HOME', 'TEMP', 'TMP' | ForEach-Object {
    $saved[$_] = [Environment]::GetEnvironmentVariable($_)
}
Push-Location $root
try {
    $env:MSYSTEM = 'UCRT64'
    $env:CHERE_INVOKING = '1'
    $env:HOME = '/home/build'
    $env:TEMP = (Resolve-Path "$msys/tmp").Path
    $env:TMP = $env:TEMP
    & "$msys/usr/bin/bash.exe" -lc 'bash tools/airplay/build.sh'
    if ($LASTEXITCODE -ne 0) { throw "UxPlay build or smoke check failed" }
    if ($Media) {
        & "$msys/usr/bin/bash.exe" -lc 'bash tools/airplay/media.sh'
        if ($LASTEXITCODE -ne 0) { throw "Media smoke check failed" }
    }
} finally {
    foreach ($key in $saved.Keys) {
        [Environment]::SetEnvironmentVariable($key, $saved[$key])
    }
    Pop-Location
}
