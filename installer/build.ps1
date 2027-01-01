#Requires -Version 7.3
param(
    [ValidateSet('x64', 'arm64')][string[]]$Architecture = @('x64', 'arm64'),
    [string]$Version,
    [string]$Directory = (Join-Path $PSScriptRoot '..\dist'),
    [string]$ToolDirectory
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
. "$PSScriptRoot\payload.ps1"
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

function Write-Payload($root) {
    # WiX's Files wildcard uses file key paths. Per-user components need HKCU key paths instead.
    $xml = [xml]'<Include xmlns="http://wixtoolset.org/schemas/v4/wxs" />'
    function Add-Element($parent, $name, $attributes) {
        $node = $xml.CreateElement($name, $xml.DocumentElement.NamespaceURI)
        foreach ($key in $attributes.Keys) { $node.SetAttribute($key, $attributes[$key]) }
        return $parent.AppendChild($node)
    }

    $directories = @{ $root = $xml.DocumentElement }
    $folders = @(Get-Item -LiteralPath $root) + @(Get-ChildItem -LiteralPath $root -Recurse -Directory -Force | Sort-Object FullName)
    foreach ($folder in $folders) {
        $relative = [IO.Path]::GetRelativePath($root, $folder.FullName)
        # Keep component identity stable across releases and independent of the build directory.
        $bytes = [Text.Encoding]::UTF8.GetBytes("Rusty $App\$relative")
        $hash = [Security.Cryptography.SHA256]::HashData($bytes)
        $guid = [guid]::new([byte[]]$hash[0..15])
        $id = "Payload_$($guid.ToString('N'))"
        if ($relative -ne '.') {
            $directories[$folder.FullName] = Add-Element $directories[$folder.Parent.FullName] 'Directory' @{ Name = $folder.Name }
        }
        $component = Add-Element $directories[$folder.FullName] 'Component' @{ Id = $id; Guid = $guid; Feature = 'DesktopApp' }
        if ($relative -ne '.') {
            $null = Add-Element $component 'RemoveFolder' @{ On = 'uninstall' }
        }
        $null = Add-Element $component 'RegistryValue' @{
            Root = 'HKCU'; Key = "Software\Own Apps\Installers\$App"; Name = $id
            Type = 'string'; Value = '[ProductVersion]'; KeyPath = 'yes'
        }
        foreach ($item in Get-ChildItem -LiteralPath $folder.FullName -File -Force) {
            $path = [IO.Path]::GetRelativePath($root, $item.FullName)
            if ($path -eq "$App.exe") { continue }
            $null = Add-Element $component 'File' @{ Source = '$(var.Payload)\' + $path }
        }
    }
    $xml.Save("$scratch\Payload.wxi")
}

function Set-WinUILanguages($msi) {
    # WinUI selects resources by folder. MSI's 20-character field cannot fit the DLL
    # language lists, and ICE03 rejects the gd-GB, mi-NZ and ug-CN language IDs.
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $db = $installer.OpenDatabase($msi, 1)
    $view = $db.OpenView('SELECT `File`, `FileName`, `Language` FROM `File` WHERE `Language` IS NOT NULL')
    try {
        $view.Execute()
        while ($row = $view.Fetch()) {
            $language = $row.StringData(3)
            if (($language.Length -gt 20 -or $language -in '1169', '1153', '1152') -and
                $row.StringData(2) -match '(^|\|)Microsoft\.UI\.Xaml(\.Phone)?\.dll(\.mui)?$') {
                $row.StringData(3) = '0'
                $view.Modify(2, $row)
            }
        }
        $db.Commit()
    } finally {
        $view.Close()
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($view)
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($db)
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($installer)
    }
}

function Test-InstalledPayload($root, $check, $source) {
    $expected = @{}
    foreach ($file in Get-ChildItem -LiteralPath $root -Recurse -File -Force) {
        $expected[[IO.Path]::GetRelativePath($root, $file.FullName)] = (Get-FileHash -LiteralPath $file.FullName).Hash
    }
    $package = [xml](Get-Content -LiteralPath $source -Raw)
    foreach ($file in $package.SelectNodes("//*[local-name()='File']")) {
        # WiX extracts by file ID. Reconstruct the installed path from the MSI directory tree.
        $path = $file.GetAttribute('Name')
        $folder = $file.ParentNode.ParentNode
        while ($folder.GetAttribute('Id') -ne 'AppFolder') {
            if ($folder.LocalName -ne 'Directory') { throw "Unexpected installation directory for $path." }
            $path = Join-Path $folder.GetAttribute('Name') $path
            $folder = $folder.ParentNode
        }
        $hash = (Get-FileHash -LiteralPath "$check\File\$($file.GetAttribute('Id'))").Hash
        if ($expected[$path] -ne $hash) { throw "MSI differs from ZIP: $path" }
        $expected.Remove($path)
    }
    if ($expected.Count) {
        throw "Missing from MSI: $($expected.Keys -join ', ')"
    }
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
        $root = "$scratch\app-$arch"
        [IO.Compression.ZipFile]::ExtractToDirectory("$Directory\$App-windows-$arch.zip", $root)
        $actual = Get-WinUIPayloadVersion $root $arch
        if (!$Version) { $Version = $actual }
        if ($Version -cne $actual) { throw "Expected $App $Version, found $actual for $arch." }
        Write-Payload $root
        $file = "$App-windows-$arch.msi"
        & $wix build "$PSScriptRoot\Package.wxs" -loc "$PSScriptRoot\en-us.wxl" -ext $ui `
            -arch $arch -d "App=$App" -d "Version=$Version" -d "Payload=$root" -i $scratch.FullName `
            -pdbtype none -out "$scratch\$file"
        Set-WinUILanguages "$scratch\$file"
        # ICE91 applies to per-machine installs. This package is per-user only.
        & $wix msi validate "$scratch\$file" -sice ICE91
        $check = "$scratch\check-$arch"
        & $wix msi decompile "$scratch\$file" -x $check -out "$scratch\$arch.wxs" -sui
        Test-InstalledPayload $root $check "$scratch\$arch.wxs"
    }
    foreach ($msi in Get-ChildItem -LiteralPath $scratch -Filter '*.msi' -File) {
        Move-Item -LiteralPath $msi.FullName -Destination $Directory -Force
        Get-FileHash -LiteralPath "$Directory\$($msi.Name)" | Select-Object Path, Hash
    }
} finally {
    if ($inScratch) { Pop-Location }
    $scratch.Delete($true)
}
