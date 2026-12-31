# Build an unsigned, local Windows development package without receiver binaries.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
cargo build --manifest-path "$root/Cargo.toml" --release --locked
if ($LASTEXITCODE) {throw 'Rust build failed'}
$inputs = & "$PSScriptRoot/package-inputs.ps1"
Write-Output "Packages with notices: $($inputs.count)"
$folder = [IO.Directory]::CreateDirectory("$root/target/package")
$name = "mirrway-$($inputs.version)-windows-x64-dev.zip"
$zip = Join-Path $folder.FullName $name
Add-Type -AssemblyName System.IO.Compression
# Keep the small development archive in memory. Only the ZIP and its digest
# are written, after every input has been read successfully.
$buffer = [IO.MemoryStream]::new()
try {
    $archive = [IO.Compression.ZipArchive]::new($buffer,'Create',$true)
    try {
        $built = [DateTimeOffset](Get-Item -LiteralPath $inputs.paths['mirrway.exe']).LastWriteTimeUtc
        $entries = [string[]](@($inputs.paths.Keys) + 'dependencies.csv')
        [Array]::Sort($entries,[StringComparer]::Ordinal)
        foreach ($path in $entries) {
            $entry = $archive.CreateEntry($path)
            $entry.LastWriteTime = $built
            $out = $entry.Open()
            try {
                if ($path -eq 'dependencies.csv') {
                    $out.Write($inputs.csv,0,$inputs.csv.Length)
                } else {
                    $source = [IO.File]::OpenRead($inputs.paths[$path])
                    try { $source.CopyTo($out) } finally { $source.Dispose() }
                }
            } finally { $out.Dispose() }
        }
    } finally { $archive.Dispose() }
    $bytes = $buffer.ToArray()
} finally { $buffer.Dispose() }
$hash = [Security.Cryptography.SHA256]::Create()
try {
    $digest = [BitConverter]::ToString($hash.ComputeHash($bytes)).Replace('-','').ToLowerInvariant()
    [IO.File]::WriteAllBytes($zip,$bytes)
    [IO.File]::WriteAllText("$zip.sha256","$digest  $name"+[char]10)
    Write-Output "$digest  $zip"
} finally { $hash.Dispose() }
