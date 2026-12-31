# Check the development ZIP against this checkout and its release build.
# Do not extract or execute anything from an archive during this check.
param([string]$Path, [switch]$CheckRejections)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$inputs = & "$PSScriptRoot/package-inputs.ps1"
$version = $inputs.version
$info = (Get-Item -LiteralPath "$root/target/release/mirrway.exe").VersionInfo
if ($info.ProductName -cne 'mirrway' -or $info.FileDescription -cne 'mirrway' -or
    $info.FileVersion -cne $version -or $info.ProductVersion -cne $version) {
    throw 'Check native/mirrway.rc against the Cargo package name and version'
}
if (!$Path) {$Path = "$root/target/package/mirrway-$version-windows-x64-dev.zip"}
$zip = Get-Item -LiteralPath $Path
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Get-BuildDigest([IO.Stream]$Stream) {
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        [BitConverter]::ToString($hash.ComputeHash($Stream)).Replace('-','').ToLowerInvariant()
    } finally {
        $hash.Dispose()
        $Stream.Dispose()
    }
}
$digest = Get-BuildDigest $zip.OpenRead()
if ([IO.File]::ReadAllText($zip.FullName + '.sha256').Trim() -cne "$digest  $($zip.Name)") {
    throw 'ZIP digest or filename differs from the SHA-256 sidecar'
}
function Assert-PackageContents([IO.Compression.ZipArchive]$Archive) {
    $seen = @{}
    foreach ($entry in $Archive.Entries) {
        $name = $entry.FullName
        if ($seen.ContainsKey($name)) {throw "Duplicate ZIP entry: $name"}
        $seen[$name]=$true
        if ($name -ceq 'dependencies.csv') {
            $source = [IO.MemoryStream]::new($inputs.csv,$false)
        } elseif ($inputs.paths.ContainsKey($name)) {
            $source = [IO.File]::OpenRead($inputs.paths[$name])
        } else {
            throw "Unexpected ZIP entry: $name"
        }
        $length = $source.Length
        $expected = Get-BuildDigest $source
        if ($entry.Length -ne $length -or (Get-BuildDigest $entry.Open()) -cne $expected) {
            throw "ZIP entry differs from the build: $name"
        }
    }
    foreach ($name in @($inputs.paths.Keys) + 'dependencies.csv') {
        if (!$seen.ContainsKey($name)) {throw "Missing ZIP entry: $name"}
    }
}

$archive = [IO.Compression.ZipFile]::OpenRead($zip.FullName)
try {
    Assert-PackageContents $archive
    Write-Output "PASS: release EXE, guides, SHA-256 and $($inputs.count) dependency records with matching notices"
} finally { $archive.Dispose() }

if ($CheckRejections) {
    # Exercise contents checks independently of the sidecar. Work only on
    # copies in memory, including substitutions which preserve the byte count.
    $notice = $inputs.paths.Keys | Where-Object { $_.StartsWith('licenses/') } | Select-Object -First 1
    foreach ($item in $notice,'dependencies.csv','missing','extra.dll') {
        $buffer = [IO.MemoryStream]::new()
        try {
            $bytes = [IO.File]::ReadAllBytes($zip.FullName)
            $buffer.Write($bytes,0,$bytes.Length)
            $buffer.Position = 0
            $copy = [IO.Compression.ZipArchive]::new($buffer,'Update',$true)
            try {
                if ($item -eq 'missing') {
                    $copy.GetEntry($notice).Delete()
                    $expectedError = "Missing ZIP entry: $notice"
                } elseif ($item -eq 'extra.dll') {
                    $null = $copy.CreateEntry($item)
                    $expectedError = "Unexpected ZIP entry: $item"
                } else {
                    $stream = $copy.GetEntry($item).Open()
                    try {
                        $changed = $stream.ReadByte() -bxor 1
                        $stream.Position = 0
                        $stream.WriteByte($changed)
                    } finally { $stream.Dispose() }
                    $expectedError = "ZIP entry differs from the build: $item"
                }
            } finally { $copy.Dispose() }
            $buffer.Position = 0
            $check = [IO.Compression.ZipArchive]::new($buffer,'Read')
            try {
                Assert-PackageContents $check
                throw "Accepted invalid ZIP: $item"
            } catch {
                if ($_.Exception.Message -cne $expectedError) {throw}
                Write-Output "PASS: rejected $item"
            } finally { $check.Dispose() }
        } finally { $buffer.Dispose() }
    }
}
