param([Parameter(Mandatory)][string]$Tag)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or
    $env:GITHUB_ACTOR_ID -cne '12709019' -or $env:GITHUB_ACTOR -cne 'atulmgupta' -or
    $env:GITHUB_TRIGGERING_ACTOR -cne 'atulmgupta' -or $env:GITHUB_RUN_ATTEMPT -cne '1' -or
    $env:GITHUB_WORKFLOW_REF -cne "$env:GITHUB_REPOSITORY/.github/workflows/store-publish.yml@refs/heads/main") {
    throw 'Store submission requires a fresh manual approval by @atulmgupta on main.'
}
$event = Get-Content -LiteralPath $env:GITHUB_EVENT_PATH -Raw | ConvertFrom-Json
if ($Tag -cnotmatch '^v[1-9][0-9]*\.[0-9]+\.[0-9]+$' -or $event.inputs.tag -cne $Tag -or
    $event.inputs.submit -cne 'true' -or $event.inputs.check_access -ceq 'true' -or
    $event.inputs.approved_commit -cne $env:GITHUB_SHA) {
    throw 'Approve the release tag and full 40-character main commit ID together.'
}

& "$PSScriptRoot\require-merge.ps1"
$api = "repos/$env:GITHUB_REPOSITORY"
$latest = gh api "$api/releases/latest" | ConvertFrom-Json
$ref = gh api "$api/git/ref/tags/$Tag" | ConvertFrom-Json
if ($latest.tag_name -cne $Tag -or $latest.draft -or $latest.prerelease -or !$latest.published_at -or
    $ref.object.type -cne 'commit' -or $ref.object.sha -cne $env:GITHUB_SHA) {
    throw 'Only the latest stable release tagged at the approved main commit can be submitted.'
}
$runs = gh api "$api/actions/workflows/windows.yml/runs?head_sha=$env:GITHUB_SHA&branch=main&status=success&per_page=100" | ConvertFrom-Json
if (!($runs.workflow_runs | Where-Object {
    $_.head_sha -ceq $env:GITHUB_SHA -and $_.head_branch -ceq 'main' -and
    $_.event -cin 'push','workflow_dispatch' -and $_.conclusion -ceq 'success'
})) { throw 'Windows CI must have passed on this merged main commit.' }
