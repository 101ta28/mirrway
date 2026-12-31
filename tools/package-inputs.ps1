# Resolve the allowlist from trusted local inputs, never from a ZIP or its CSV.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$metadata = cargo metadata --manifest-path "$root/Cargo.toml" --format-version 1 --filter-platform x86_64-pc-windows-msvc --locked --offline | ConvertFrom-Json
if ($LASTEXITCODE) {throw 'Cannot inventory locked dependencies'}
$version = ($metadata.packages | Where-Object name -eq mirrway).version
$paths = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
$paths.Add('mirrway.exe', "$root/target/release/mirrway.exe")
$paths.Add('notice-sources.csv', "$root/tools/notices/sources.csv")
# Do not pick up local notes, recordings or measurement results under docs/.
$guides = @(
    'README.md', 'PRD.md', 'THIRD_PARTY_NOTICES.md',
    'docs/acceptance.md', 'docs/airplay-build.md', 'docs/architecture.md',
    'docs/compatibility.md', 'docs/implementation-status.md', 'docs/test-plan.md',
    'docs/adr/0001-transport-backends.md', 'docs/adr/0002-receiver-processes.md'
)
foreach ($name in $guides + @('Cargo.lock','tools/airplay/ucrt64-packages.txt')) {
    $paths.Add($name, (Join-Path $root $name))
}
foreach ($name in $guides) {
    $page = Get-Item -LiteralPath $paths[$name]
    foreach ($match in [regex]::Matches([IO.File]::ReadAllText($page.FullName), '\]\(([^)#]+)')) {
        $path = $match.Groups[1].Value
        if ($path -match '^https?://') {continue}
        $absolute = [IO.Path]::GetFullPath((Join-Path $page.DirectoryName $path))
        if (!$absolute.StartsWith($root + '\',[StringComparison]::OrdinalIgnoreCase) -or
            !$paths.ContainsKey($absolute.Substring($root.Length + 1).Replace('\','/'))) {
            throw "Broken ZIP link in $name -> $path"
        }
    }
}

$notices = Import-Csv -LiteralPath $paths['notice-sources.csv']
$inventory = foreach ($dep in $metadata.packages) {
    if (!$dep.source) {continue}
    $source = Split-Path -Parent $dep.manifest_path
    $files = @(Get-ChildItem -LiteralPath $source -File | Where-Object Name -Match '^(licen[cs]e|copying|notice|copyright)')
    $origin = 'crate'
    # Some crates only publish notices in their upstream workspace root.
    # Require both the locked version and the embedded git revision to match.
    foreach ($extra in $notices) {
        if ($extra.name -ne $dep.name -or $extra.version -ne $dep.version) {continue}
        $vcs = Get-Content -LiteralPath (Join-Path $source '.cargo_vcs_info.json') -Raw | ConvertFrom-Json
        if ($vcs.git.sha1 -ne $extra.revision -or $extra.directory -notmatch '^[a-z0-9_-]+$' -or
            $extra.origin -notin 'upstream','supplement' -or
            ($extra.origin -eq 'upstream' -and !$extra.source.Contains("/$($extra.revision)/")) -or
            $extra.filename -notmatch '^LICENSE(-[A-Z]+)?$') {throw "Unverified notice for $($dep.name)"}
        $file = Get-Item -LiteralPath "$root/tools/notices/$($extra.directory)/$($extra.filename)"
        if ((git -C $root hash-object --no-filters $file.FullName) -ne $extra.blob) {throw "Notice mismatch for $($dep.name)"}
        $files += $file
        $origin = $extra.origin
    }
    if (!$files.Count) {throw "Missing notice for $($dep.name) $($dep.version)"}
    foreach ($file in $files) {
        if (!$file.Length -or $file.Name -notmatch '^(licen[cs]e|copying|copyright|notice)[a-z0-9._ -]*$' -or
            $file.Name -match '\.(exe|dll|sys|ps1|cmd|bat|msi|com|lib)$') {
            throw "Unexpected notice for $($dep.name): $($file.Name)"
        }
        $paths.Add("licenses/$($dep.name)-$($dep.version)/$($file.Name)", $file.FullName)
    }
    [PSCustomObject]@{name=$dep.name;version=$dep.version;license=$dep.license;repository=$dep.repository;files=$files.Count;notices=$origin}
}

# Make the generated inventory byte-identical in Windows PowerShell 5.1 and PowerShell 7.
$csvOptions = @{}
if ($PSVersionTable.PSVersion.Major -lt 6) {$csvOptions.NoTypeInformation = $true}
$csv = [string[]]($inventory | ConvertTo-Csv @csvOptions)
[Array]::Sort($csv,1,($csv.Length - 1),[StringComparer]::Ordinal)
$utf8 = [Text.UTF8Encoding]::new($true)
[PSCustomObject]@{
    version = $version
    paths = $paths
    count = $inventory.Count
    csv = [byte[]]($utf8.GetPreamble() + $utf8.GetBytes([string]::Join([Environment]::NewLine,$csv) + [Environment]::NewLine))
}
