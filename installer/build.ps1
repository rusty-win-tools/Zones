#Requires -Version 7.3
param(
    [ValidateSet('x64', 'arm64')][string[]]$Architecture = @('x64', 'arm64'),
    [string]$Version,
    [string]$Directory = (Join-Path $PSScriptRoot '..\dist'),
    [string]$ToolDirectory
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$App = 'Zones'
$wixVersion = '5.0.2'
$Directory = (Resolve-Path -LiteralPath $Directory).Path
$scratch = [IO.Directory]::CreateTempSubdirectory('rusty-msi-')

function Write-Artwork {
    $tile = (Resolve-Path -LiteralPath "$PSScriptRoot\..\store\Assets\Square150x150Logo.png").Path
    $png = [IO.File]::ReadAllBytes($tile)
    # An ICO may contain an unmodified PNG as its image resource.
    [byte[]]$header = 0,0,1,0,1,0,150,150,0,0,1,0,32,0
    [IO.File]::WriteAllBytes("$scratch\Product.ico", $header + [BitConverter]::GetBytes($png.Length) +
        [BitConverter]::GetBytes(22) + $png)
    Add-Type -AssemblyName System.Drawing
    $logo = [Drawing.Image]::FromFile($tile)
    try {
        if ($logo.Width -ne 150 -or $logo.Height -ne 150) { throw 'Expected a 150px square logo.' }
        foreach ($height in 312, 58) {
            $image = [Drawing.Bitmap]::new(493, $height, [Drawing.Imaging.PixelFormat]::Format24bppRgb)
            $g = [Drawing.Graphics]::FromImage($image)
            $brush = [Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(17, 26, 39))
            try {
                $g.Clear([Drawing.Color]::White)
                $g.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
                if ($height -eq 312) {
                    $g.FillRectangle($brush, 0, 0, 156, $height)
                    $g.DrawImage($logo, 29, 107, 98, 98)
                    $name = 'Welcome'
                } else {
                    $g.DrawImage($logo, 438, 7, 44, 44)
                    $name = 'Banner'
                }
                $image.Save("$scratch\$name.bmp", [Drawing.Imaging.ImageFormat]::Bmp)
            } finally { $brush.Dispose(); $g.Dispose(); $image.Dispose() }
        }
    } finally { $logo.Dispose() }
}

function Expand-Payload($arch) {
    $zip = [IO.Compression.ZipFile]::OpenRead("$Directory\$App-windows-$arch.zip")
    $exe = "$scratch\$App.exe"
    try {
        $entry = $zip.GetEntry("$App.exe")
        if (!$entry -or @($zip.Entries | Where-Object FullName -eq "$App.exe").Count -ne 1) {
            throw "Expected one $App.exe in $($zip.Entries.Count)-file archive for $arch."
        }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $exe, $true)
    } finally { $zip.Dispose() }
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($exe))
    try {
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadUInt32()
        $machine = @{ x64 = 0x8664; arm64 = 0xaa64 }[$arch]
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $machine) {
            throw "Expected a Windows $arch executable."
        }
    } finally { $reader.Dispose() }
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($exe)
    if ($info.ProductName -cne $App -or $info.FileVersion -cne $info.ProductVersion -or
        $info.FileVersion -notmatch '^[1-9]\d*\.\d+\.\d+$') { throw "Invalid $App version resource." }
    return $info.FileVersion
}

try {
    if ($ToolDirectory) {
        $ToolDirectory = (Resolve-Path -LiteralPath $ToolDirectory).Path
    } else {
        $ToolDirectory = "$scratch\tools"
        dotnet tool install wix --tool-path $ToolDirectory --version $wixVersion
        Push-Location -LiteralPath $ToolDirectory
        try { & .\wix.exe extension add "WixToolset.UI.wixext/$wixVersion" } finally { Pop-Location }
    }
    $wix = "$ToolDirectory\wix.exe"
    $ui = "$ToolDirectory\.wix\extensions\WixToolset.UI.wixext\$wixVersion\wixext5\WixToolset.UI.wixext.dll"
    if ((& $wix --version) -notlike "$wixVersion+*" -or !(Test-Path -LiteralPath $ui)) {
        throw "Expected WiX and WixToolset.UI.wixext $wixVersion."
    }
    Write-Artwork
    Push-Location -LiteralPath $scratch.FullName
    $inScratch = $true
    foreach ($arch in $Architecture) {
        $arch = $arch.ToLowerInvariant()
        $actual = Expand-Payload $arch
        if (!$Version) { $Version = $actual }
        if ($Version -cne $actual) { throw "Expected $App $Version, found $actual for $arch." }
        $file = "$App-windows-$arch.msi"
        & $wix build "$PSScriptRoot\Package.wxs" -loc "$PSScriptRoot\en-us.wxl" -ext $ui `
            -arch $arch -d "App=$App" -d "Version=$Version" `
            -pdbtype none -out "$scratch\$file"
        # ICE91 applies to per-machine installs. This package is per-user only.
        & $wix msi validate "$scratch\$file" -sice ICE91
        $check = "$scratch\check-$arch"
        & $wix msi decompile "$scratch\$file" -x $check -out "$scratch\$arch.wxs" -sui
        $payload = @(Get-ChildItem -LiteralPath $check -Recurse -File -Filter 'Executable')
        if ($payload.Count -ne 1 -or (Get-FileHash -LiteralPath $payload[0].FullName).Hash -ne
            (Get-FileHash -LiteralPath "$scratch\$App.exe").Hash) {
            $found = (Get-ChildItem -LiteralPath $check -Recurse -File).Name -join ', '
            throw "MSI payload differs from the original $arch executable. Extracted: $found"
        }
    }
    foreach ($msi in Get-ChildItem -LiteralPath $scratch -Filter '*.msi' -File) {
        Move-Item -LiteralPath $msi.FullName -Destination $Directory -Force
        Get-FileHash -LiteralPath "$Directory\$($msi.Name)" | Select-Object Path, Hash
    }
} finally {
    if ($inScratch) { Pop-Location }
    $scratch.Delete($true)
}
