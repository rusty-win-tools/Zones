function Get-WinUIPayloadVersion([string]$Root, [string]$Architecture) {
    foreach ($file in 'Zones.dll', 'Zones.pri', 'Zones.runtimeconfig.json', 'Zones.deps.json',
        'hostfxr.dll', 'hostpolicy.dll', 'Microsoft.UI.Xaml.Controls.pri', 'Microsoft.WindowsAppRuntime.pri',
        'App.ico', 'Logo.png', 'LICENSE', 'README.md', 'docs\images\banner.svg', 'docs\images\icon.svg') {
        if (!(Test-Path -LiteralPath "$Root\$file" -PathType Leaf) -or !(Get-Item -LiteralPath "$Root\$file").Length) {
            throw "Missing or empty file in the $Architecture WinUI package: $file"
        }
    }

    $machine = @{ x64 = 0x8664; arm64 = 0xaa64 }[$Architecture]
    foreach ($file in 'Zones.exe', 'rusty-zones-engine.exe', 'coreclr.dll', 'Microsoft.UI.Xaml.dll', 'Microsoft.WindowsAppRuntime.dll') {
        $reader = [IO.BinaryReader]::new([IO.File]::OpenRead("$Root\$file"))
        try {
            # The PE signature and COFF machine field follow the offset at DOS header byte 0x3c.
            $reader.BaseStream.Position = 0x3c
            $reader.BaseStream.Position = $reader.ReadUInt32()
            if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $machine) {
                throw "Expected a native Windows $Architecture binary: $file"
            }
        } finally { $reader.Dispose() }
    }

    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo("$Root\Zones.exe")
    $version = $info.ProductVersion
    $deps = Get-Content -LiteralPath "$Root\Zones.deps.json" -Raw | ConvertFrom-Json -AsHashtable
    if ($info.ProductName -cne 'Zones' -or $version -notmatch '^[1-9]\d*\.\d+\.\d+$' -or
        $info.FileVersion -cne "$version.0" -or !$deps.libraries.ContainsKey("Zones/$version") -or
        $deps.runtimeTarget.name -notlike "*/win-$Architecture") {
        throw "Invalid Zones version or runtime in the $Architecture package."
    }
    return $version
}
