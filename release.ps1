#Requires -Version 7.3
param(
    [ValidateSet('x64', 'arm64')]
    [string]$Architecture = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString(),
    [string]$Version = $env:WINDOWS_RELEASE_VERSION
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location -LiteralPath $PSScriptRoot
. .\installer\payload.ps1
if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {
    $env:Path = "$HOME\.cargo\bin;$env:Path"
}
if (!$Version) {
    $Version = (ConvertFrom-StringData ((& .\.github\scripts\version.ps1) -join "`n")).version
}
if ($Version -notmatch '^[1-9]\d*\.\d+\.\d+$') { throw "Invalid release version: $Version" }
$arch = $Architecture.ToLowerInvariant()
$native = $arch -eq [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
$target, $platform = switch ($arch) {
    'x64'   { 'x86_64-pc-windows-msvc', 'x64' }
    'arm64' { 'aarch64-pc-windows-msvc', 'ARM64' }
    default { throw "Unsupported Windows architecture: $arch" }
}
$crt = Get-ChildItem '.\target\crt\Contents\VC\Tools\MSVC\*' -Directory -ErrorAction SilentlyContinue |
    Where-Object { Test-Path -LiteralPath "$_\lib\$arch" } |
    Sort-Object Name -Descending | Select-Object -First 1
if ($crt) {
    $env:LIB = "$crt\lib\$arch;$crt\lib\onecore\$arch;$env:LIB"
    $env:INCLUDE = "$crt\include;$env:INCLUDE"
}
$project = '.\winui\RustyZones.csproj'
$manifest = '.\winui\engine\Cargo.toml'
$cargoArgs = @('--release', '--locked', '--manifest-path', $manifest, '--target', $target, '--target-dir', '.\target\winui')
$dist = (New-Item -ItemType Directory -Force dist).FullName
$archive = "$dist\Zones-windows-$arch.zip"
$scratch = [IO.Directory]::CreateTempSubdirectory('zones-publish-')
$publish = "$scratch\app"
$pending = "$scratch\Zones.zip"
$previousFlags = $env:RUSTFLAGS
try {
    Write-Host "Building Zones $Version for win-$arch"
    # Compile native dependencies with the same CRT as the executable.
    $env:RUSTFLAGS = "$previousFlags -C target-feature=+crt-static".Trim()
    cargo fmt --manifest-path $manifest --all --check
    $testArgs = @()
    if (!$native) {
        Write-Host "Cross-compiling tests without executing them. Run them on Windows $arch."
        $testArgs = @('--no-run')
    }
    cargo test @cargoArgs -q @testArgs
    cargo clippy @cargoArgs --all-targets -q -- -D warnings

    dotnet publish $project -c Release -r "win-$arch" --self-contained true -p:Platform=$platform `
        -p:WindowsAppSDKSelfContained=true -p:Version=$Version -p:DebugType=None -p:DebugSymbols=false -o $publish
    if ((Get-WinUIPayloadVersion $publish $arch) -cne $Version) { throw "Expected Zones $Version for $arch." }
    if ($native) {
        $localData = $env:LOCALAPPDATA
        try {
            $env:LOCALAPPDATA = "$scratch\profile"
            $reply = '{"op":"__ping"}' | & "$publish\rusty-zones-engine.exe" | ConvertFrom-Json
            if ($reply.data -ne $true) { throw 'The published Rust engine did not respond.' }
        } finally { $env:LOCALAPPDATA = $localData }
    }

    $makePri = dotnet msbuild $project -nologo -getProperty:MakePriExeFullPath `
        -p:Configuration=Release -p:RuntimeIdentifier=win-$arch -p:Platform=$platform
    & $makePri dump /if "$publish\Zones.pri" /of "$scratch\resources.xml" | Out-Null
    $resources = [xml](Get-Content -LiteralPath "$scratch\resources.xml" -Raw)
    $embedded = $resources.SelectNodes("//NamedResource[Candidate/@type='EmbeddedData']").name
    foreach ($page in Get-ChildItem -LiteralPath .\winui -File -Filter '*.xaml') {
        if ("$($page.BaseName).xbf" -notin $embedded) { throw "Missing compiled XAML: $($page.Name)" }
    }

    [IO.Compression.ZipFile]::CreateFromDirectory($publish, $pending)
    $zip = [IO.Compression.ZipFile]::OpenRead($pending)
    try {
        $files = @(Get-ChildItem -LiteralPath $publish -File -Recurse -Force)
        if ($files.Count -ne $zip.Entries.Count) { throw 'Unexpected ZIP entry count.' }
        foreach ($file in $files) {
            $name = [IO.Path]::GetRelativePath($publish, $file.FullName).Replace('\', '/')
            $stream = $zip.GetEntry($name).Open()
            try {
                if ((Get-FileHash -InputStream $stream).Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) {
                    throw "Archive mismatch: $name"
                }
            } finally { $stream.Dispose() }
        }
    } finally { $zip.Dispose() }
    Move-Item -LiteralPath $pending -Destination $archive -Force
} finally {
    $env:RUSTFLAGS = $previousFlags
    $scratch.Delete($true)
}
Get-FileHash $archive | Select-Object -ExpandProperty Hash
