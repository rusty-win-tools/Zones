param(
    [ValidateSet('x64', 'arm64')]
    [string]$Architecture = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
)

$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {
    $env:Path = "$HOME\.cargo\bin;$env:Path"
}
$arch = $Architecture.ToLowerInvariant()
$native = $arch -eq [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
$target, $machine = switch ($arch) {
    'x64'   { 'x86_64-pc-windows-msvc', 0x8664 }
    'arm64' { 'aarch64-pc-windows-msvc', 0xaa64 }
    default { throw "Unsupported Windows architecture: $arch" }
}
$metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Cannot read Cargo metadata' }
$package = $metadata.packages[0].name
$name = $package.Substring(0,1).ToUpperInvariant() + $package.Substring(1)
Write-Host "Building $name for $target"
cargo fmt --all --check
if ($LASTEXITCODE) { throw 'Formatting failed' }
$previousFlags = $env:RUSTFLAGS
try {
    # Build native dependencies with the same CRT as the executable, not just the final crate.
    $env:RUSTFLAGS = "$previousFlags -C target-feature=+crt-static".Trim()
    $testArgs = @()
    if (!$native) {
        Write-Host "Cross-compiling tests without executing them. Run them on Windows $arch."
        $testArgs = @('--no-run')
    }
    cargo test --release --locked --target $target -q @testArgs
    if ($LASTEXITCODE) { throw 'Tests failed' }
    cargo clippy --release --locked --target $target --all-targets -q -- -D warnings
    if ($LASTEXITCODE) { throw 'Lint failed' }
    cargo build --release --locked --target $target -q
    if ($LASTEXITCODE) { throw 'Link failed' }
} finally {
    $env:RUSTFLAGS = $previousFlags
}
$dist = (New-Item -ItemType Directory -Force dist).FullName
$binary = "$($metadata.target_directory)\$target\release\$package.exe"
# The PE signature and COFF machine field follow the offset at DOS header byte 0x3c.
$reader = [System.IO.BinaryReader]::new([System.IO.File]::OpenRead($binary))
try {
    $reader.BaseStream.Position = 0x3c
    $reader.BaseStream.Position = $reader.ReadUInt32()
    if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $machine) {
        throw "Expected a native Windows $arch executable: $binary"
    }
} finally { $reader.Dispose() }
$exe = if ($native) { Join-Path $dist "$name.exe" } else { Join-Path $dist "$name-$arch.exe" }
$archive = Join-Path $dist "$name-windows-$arch.zip"
$pending = Join-Path $dist ([System.IO.Path]::GetRandomFileName())
$entries = @{
    "$name.exe" = $binary
    'README.md' = "$PSScriptRoot\README.md"
    'docs/images/banner.svg' = "$PSScriptRoot\docs\images\banner.svg"
    'docs/images/icon.svg' = "$PSScriptRoot\docs\images\icon.svg"
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
try {
    $zip = [System.IO.Compression.ZipFile]::Open($pending, 'Create')
    try {
        foreach ($entry in $entries.GetEnumerator()) {
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $entry.Value, $entry.Key) | Out-Null
        }
    } finally { $zip.Dispose() }
    $zip = [System.IO.Compression.ZipFile]::OpenRead($pending)
    try {
        foreach ($entry in $entries.GetEnumerator()) {
            $stream = $zip.GetEntry($entry.Key).Open()
            try {
                if ((Get-FileHash -InputStream $stream).Hash -ne (Get-FileHash -LiteralPath $entry.Value).Hash) {
                    throw "Archive mismatch: $($entry.Key)"
                }
            } finally { $stream.Dispose() }
        }
    } finally { $zip.Dispose() }
    Move-Item -LiteralPath $pending -Destination $archive -Force
} finally {
    if (Test-Path -LiteralPath $pending) { Remove-Item -LiteralPath $pending }
}
try {
    [System.IO.File]::Copy($binary, $exe, $true)
} catch [System.IO.IOException] {
    if (($_.Exception.HResult -band 0xffff) -notin 32,33) { throw }
    Write-Warning "$exe is in use. Close $name and extract the updated ZIP before relaunching."
}
Get-FileHash $archive | Select-Object Path,Hash
