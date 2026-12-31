param([switch]$ForGitHubRelease)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

if ($env:GITHUB_REF -cne 'refs/heads/main' -or $env:GITHUB_SHA -cnotmatch '^[0-9a-f]{40}$' -or
    $env:GITHUB_REPOSITORY -cnotmatch '^rusty-win-tools/[A-Za-z]+$') {
    throw 'Expected a Rusty app commit on main.'
}

$api = "repos/$env:GITHUB_REPOSITORY"
$main = gh api "$api/git/ref/heads/main" | ConvertFrom-Json
if ($main.object.type -cne 'commit' -or $main.object.sha -cne $env:GITHUB_SHA) {
    throw 'This run is not for the current main commit.'
}

$pulls = gh api "$api/commits/$env:GITHUB_SHA/pulls?per_page=100" | ConvertFrom-Json
$merged = @($pulls | Where-Object {
    $_.base.repo.full_name -ceq $env:GITHUB_REPOSITORY -and $_.base.ref -ceq 'main' -and
    $_.merged_at -and $_.merge_commit_sha -ceq $env:GITHUB_SHA
})
if ($merged.Count -ne 1) { throw 'Expected an exact pull request merge into main, not a direct push.' }
$pr = $merged[0]
if (!$pr.user.id -or $pr.head.sha -cnotmatch '^[0-9a-f]{40}$') { throw 'Missing PR author or head commit.' }

# GitHub enforces merge permissions, including PR-only admin bypass. Store approval is stricter.
if ($ForGitHubRelease) {
    Write-Host "Verified merge of pull request #$($pr.number) into main."
    return
}

$pages = gh api "$api/pulls/$($pr.number)/reviews?per_page=100" --paginate --slurp | ConvertFrom-Json -NoEnumerate
$decisions = @{}
foreach ($page in $pages) {
    foreach ($review in $page) {
        if (!$review.submitted_at -or $review.submitted_at -gt $pr.merged_at -or
            $review.user.type -cne 'User' -or $review.user.id -eq $pr.user.id -or
            $review.state -cnotin 'APPROVED','CHANGES_REQUESTED','DISMISSED') { continue }
        # GitHub returns reviews in chronological order. A later decision supersedes an earlier one.
        $decisions[[string]$review.user.id] = $review
    }
}
$approved = $false
foreach ($review in $decisions.Values) {
    if ($review.state -ceq 'DISMISSED' -or $review.user.login -cnotmatch '^[a-zA-Z0-9-]+$') { continue }
    $access = gh api "$api/collaborators/$($review.user.login)/permission" | ConvertFrom-Json
    if ($access.user.id -ne $review.user.id -or $access.permission -cnotin 'admin','maintain','write') { continue }
    if ($review.state -ceq 'CHANGES_REQUESTED') { throw 'A reviewer still requested changes.' }
    if ($review.state -ceq 'APPROVED' -and $review.commit_id -ceq $pr.head.sha) { $approved = $true }
}
if (!$approved) { throw 'An independent writer must approve the final PR revision before merge.' }
Write-Host "Verified approved merge of pull request #$($pr.number) into main."
