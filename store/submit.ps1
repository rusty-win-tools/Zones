#Requires -Version 7.5
param(
    [Parameter(Mandatory)][ValidatePattern('^[A-Z0-9]{12}$')][string]$ProductId,
    [Parameter(Mandatory)][string]$Bundle,
    [Parameter(Mandatory)][ValidatePattern('^[1-9][0-9]*\.[0-9]+\.[0-9]+$')][string]$Version,
    [switch]$Submit
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($Submit) {
    & "$PSScriptRoot\..\.github\scripts\approve-store.ps1" -Tag "v$Version"
}
$file = Get-Item -LiteralPath $Bundle
$zip = [IO.Compression.ZipFile]::OpenRead($file.FullName)
try {
    $reader = [IO.StreamReader]::new($zip.GetEntry('AppxMetadata/AppxBundleManifest.xml').Open())
    try { $identity = ([xml]$reader.ReadToEnd()).Bundle.Identity } finally { $reader.Dispose() }
} finally { $zip.Dispose() }
if (!$identity.Name -or !$identity.Publisher -or $identity.Version -cne "$Version.0" -or $file.Extension -ne '.msixbundle') {
    throw 'The Store bundle does not match the requested release.'
}

$resource = 'https://manage.devcenter.microsoft.com'
$token = az account get-access-token --resource $resource --query accessToken --output tsv --only-show-errors
if (!$token) { throw 'Could not obtain a Microsoft Store access token.' }
if ($env:GITHUB_ACTIONS -eq 'true') { Write-Host "::add-mask::$token" }

function Invoke-Store($Method, $Path = '', $Data = $null) {
    $request = @{
        Uri = "$resource/v1.0/my/applications/$ProductId$Path"
        Method = $Method
        Headers = @{ Authorization = "Bearer $token" }
        MaximumRedirection = 0
    }
    if ($null -ne $Data) {
        $request.ContentType = 'application/json; charset=utf-8'
        $request.Body = ConvertTo-Json -InputObject $Data -Depth 100 -Compress
    }
    try {
        $response = Invoke-WebRequest @request
    } catch {
        throw "Store $Method $ProductId$Path failed (HTTP $([int]$_.Exception.Response.StatusCode)). Check Partner Center before retrying."
    }
    # Keep dates and listing keys unchanged when round-tripping the cloned submission.
    ConvertFrom-Json -InputObject $response.Content -AsHashtable -DateKind String
}

function Get-BundleVersion($Submission) {
    $packages = $Submission.applicationPackages
    if ($packages.Count -ne 1 -or $packages[0].fileStatus -ne 'Uploaded' -or
        $packages[0].fileName -notlike '*.msixbundle' -or !$packages[0].version) {
        throw 'Expected a single published MSIX bundle. Review the packages in Partner Center.'
    }
    [version]$packages[0].version
}

$app = Invoke-Store GET
if ($app.id -cne $ProductId -or $app.packageIdentityName -cne $identity.Name -or $app.publisherName -cne $identity.Publisher) {
    throw 'Product ID, package identity or publisher does not match the Store bundle.'
}
$publishedId = $app.lastPublishedApplicationSubmission.id
if (!$Submit) {
    Write-Host "Read access confirmed for $ProductId. Published: $([bool]$publishedId). Pending: $([bool]$app.pendingApplicationSubmission). No changes made."
    return
}
if ($app.pendingApplicationSubmission -or $publishedId -notmatch '^\d+$') {
    throw 'The first listing must be live with no pending draft or certification. Retry once the product is available.'
}
$live = Invoke-Store GET "/submissions/$publishedId"
if ($live.id -ne $publishedId -or $live.status -ne 'Published' -or $live.visibility -ne 'Public' -or
    $live.targetPublishMode -ne 'Immediate' -or $live.packageDeliveryOptions.packageRollout.isPackageRollout) {
    throw 'Approved updates require a published, public listing with immediate publication and no gradual rollout.'
}
$current = Get-BundleVersion $live
if ($current -ge [version]$identity.Version) {
    Write-Host "The Store already has version $current or newer. No changes made."
    return
}

$payload = Join-Path ([IO.Path]::GetTempPath()) "$([guid]::NewGuid()).zip"
try {
    Compress-Archive -LiteralPath $file.FullName -DestinationPath $payload -CompressionLevel NoCompression
    $draft = Invoke-Store POST '/submissions'
    if ($draft.id -notmatch '^\d+$' -or $draft.id -eq $publishedId -or $draft.status -ne 'PendingCommit' -or
        (Get-BundleVersion $draft) -ne $current -or $draft.fileUploadUrl -notmatch '^https://[a-z0-9]+\.blob\.core\.windows\.net/') {
        throw 'Unexpected submission copy or upload destination. Review Partner Center before retrying.'
    }
    $path = "/submissions/$($draft.id)"
    $upload = $draft.fileUploadUrl
    $draft.Remove('fileUploadUrl')
    # Replace only the inherited package in this newly created copy, never an existing draft.
    $draft.applicationPackages[0].fileStatus = 'PendingDelete'
    $draft.applicationPackages += @{
        fileName = $file.Name
        fileStatus = 'PendingUpload'
        minimumDirectXVersion = 'None'
        minimumSystemRam = 'None'
    }
    $draft.targetPublishMode = 'Immediate'
    $updated = Invoke-Store PUT $path $draft
    if ($updated.id -ne $draft.id -or $updated.statusDetails.errors.Count) { throw 'Store rejected the package update.' }
    try {
        $null = Invoke-WebRequest -Method Put -Uri $upload -Headers @{ 'x-ms-blob-type' = 'BlockBlob' } `
            -InFile $payload -ContentType 'application/zip' -MaximumRedirection 0
    } catch {
        throw "Upload failed for submission $($draft.id). It has not been committed."
    }
} finally {
    [IO.File]::Delete($payload)
}

$result = Invoke-Store POST "$path/commit"
for ($attempt = 0; $result.status -eq 'CommitStarted' -and $attempt -lt 60; $attempt++) {
    Start-Sleep -Seconds 15
    $result = Invoke-Store GET "$path/status"
}
if ($result.status -notin 'PreProcessing','Certification','PendingPublication','Publishing','Published','Release') {
    throw "Store submission $($draft.id): $($result.status). Check Partner Center before retrying."
}
Write-Host "Store accepted $($file.Name) as submission $($draft.id): $($result.status)."
