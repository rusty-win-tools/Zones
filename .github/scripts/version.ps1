$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$project = [xml](Get-Content -Raw -LiteralPath "$PSScriptRoot\..\..\winui\RustyZones.csproj")
$app = $project.SelectSingleNode('/Project/PropertyGroup/AssemblyName').InnerText
$version = [version]$project.SelectSingleNode('/Project/PropertyGroup/Version').InnerText
$stable = '^v[0-9]+\.[0-9]+\.[0-9]+$'
$tags = @(git tag --merged HEAD --sort=-version:refname --list 'v*' | Where-Object { $_ -cmatch $stable })

if ($tags.Count) {
    $tag = $tags[0]
    $last = [version]$tag.Substring(1)
    if ((git rev-list -1 $tag) -eq (git rev-parse HEAD)) {
        $version = $last
    } elseif ($version -le $last) {
        $subjects = @(git log --format=%s "$tag..HEAD")
        $breaking = git log -1 --format=%H '--grep=^BREAKING[ -]CHANGE:' "$tag..HEAD"
        $version = if ($breaking -or $subjects -match '^[a-z]+(\([^)]+\))?!:|^BREAKING\b') {
            [version]::new($last.Major + 1, 0, 0)
        } elseif ($subjects -match '^feat(\([^)]+\))?:') {
            [version]::new($last.Major, $last.Minor + 1, 0)
        } else {
            [version]::new($last.Major, $last.Minor, $last.Build + 1)
        }
    }
}

# Squash merges do not inherit releases tagged on the PR branch.
$allTags = @(git tag --sort=-version:refname --list 'v*' | Where-Object { $_ -cmatch $stable })
if ($allTags.Count -and !(git tag --points-at HEAD --list "v$version")) {
    $highest = [version]$allTags[0].Substring(1)
    if ($version -le $highest) {
        $version = [version]::new($highest.Major, $highest.Minor, $highest.Build + 1)
    }
}

if ($version.Major -lt 1 -or $version.Major -gt 255 -or $version.Minor -gt 255 -or
    $version.Build -lt 0 -or $version.Build -gt 65535 -or $version.Revision -ne -1) {
    throw "Version $version cannot be represented as a Windows release version."
}
"app=$app"
"version=$version"
