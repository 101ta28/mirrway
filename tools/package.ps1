# Build an unsigned, local Windows development package, with no third-party receiver binaries.
$ErrorActionPreference = 'Stop'
Set-Location (Resolve-Path "$PSScriptRoot/..")
cargo build --release --locked
if ($LASTEXITCODE) {throw 'Rust build failed'}
$metadata = cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc --locked --offline | ConvertFrom-Json
if ($LASTEXITCODE) {throw 'Cannot inventory locked dependencies'}
$root = Join-Path $PWD 'target/package'
$name = "mirrway-$($metadata.packages | Where-Object name -eq mirrway | ForEach-Object version)-windows-x64-dev"
$stage = Join-Path $root ([guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($stage) | Out-Null
Copy-Item -LiteralPath target/release/mirrway.exe, THIRD_PARTY_NOTICES.md, Cargo.lock, README.md -Destination $stage
Copy-Item -LiteralPath docs -Destination $stage -Recurse
Copy-Item -LiteralPath tools/airplay/ucrt64-packages.txt -Destination $stage
$inventory = foreach ($dep in ($metadata.packages | Sort-Object name, version)) {
    if (!$dep.source) {continue}
    $source = Split-Path -Parent $dep.manifest_path
    $files = @(Get-ChildItem -LiteralPath $source -File | Where-Object Name -Match '^(license|copying|notice|copyright)')
    if ($files.Count) {
        $path = Join-Path $stage ("licenses/" + $dep.name + "-" + $dep.version)
        [IO.Directory]::CreateDirectory($path) | Out-Null
        foreach ($file in $files) {Copy-Item -LiteralPath $file.FullName -Destination $path}
    }
    [PSCustomObject]@{name=$dep.name;version=$dep.version;license=$dep.license;repository=$dep.repository;files=$files.Count}
}
$inventory | Export-Csv -Encoding utf8 -NoTypeInformation -LiteralPath (Join-Path $stage 'dependencies.csv')
Write-Output ("Packages: {0}, no root notice file: {1}" -f $inventory.Count, @($inventory | Where-Object files -eq 0).Count)
$zip=Join-Path $root "$name.zip"
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory($stage,"$stage.zip")
[IO.File]::Copy("$stage.zip",$zip,$true)
$hash=[System.Security.Cryptography.SHA256]::Create()
try {
    $digest=[BitConverter]::ToString($hash.ComputeHash([IO.File]::ReadAllBytes($zip))).Replace('-','').ToLowerInvariant()
    [IO.File]::WriteAllText("$zip.sha256","$digest  $name.zip"+[char]10)
    Write-Output "$digest  $zip"
} finally { $hash.Dispose() }
