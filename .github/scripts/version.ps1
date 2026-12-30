$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$package = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).packages[0]
$app = $package.name.Substring(0, 1).ToUpperInvariant() + $package.name.Substring(1)
$version = [version]$package.version
$tags = @(git tag --merged HEAD --sort=-version:refname --list 'v*' |
    Where-Object { $_ -cmatch '^v[0-9]+\.[0-9]+\.[0-9]+$' })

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
if ($version.Major -lt 1 -or $version.Major -gt 65535 -or $version.Minor -gt 65535 -or
    $version.Build -lt 0 -or $version.Build -gt 65535 -or $version.Revision -ne -1) {
    throw "Version $version cannot be represented as a Store version with revision zero."
}
"app=$app"
"version=$version"
