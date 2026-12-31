# Microsoft Store packaging

**Microsoft Store publishing is paused.** The workflow is archived as
`store/store-publish.yml.disabled`. The Store instructions below apply only
after it is restored to `.github/workflows/store-publish.yml` and enabled.

Merging a PR into `main`, including an admin merge, triggers a GitHub release
after the security checks, tests and native builds pass. It includes per-user
MSI installers, portable EXEs and ZIPs for x64 and ARM64, and SHA-256 checksums.
The GitHub release workflow does not package or submit to the Microsoft Store.

## First submission

1. Sign in to [Partner Center](https://partner.microsoft.com/dashboard),
   complete developer verification and reserve the app name as an **MSIX**
   product. Each app needs its own reservation, not another app's identity.
2. In this repository, open **Settings > Secrets and variables > Actions >
   Variables**. Copy the following values exactly from **Product identity**
   and the app name reservation. These are repository variables, not secrets.

   | Variable | Value |
   | --- | --- |
   | `STORE_PACKAGE_NAME` | Package/Identity/Name, not the family name or product ID |
   | `STORE_PUBLISHER` | Package/Identity/Publisher, including `CN=` |
   | `STORE_PUBLISHER_DISPLAY_NAME` | Package/Properties/PublisherDisplayName |
   | `STORE_DISPLAY_NAME` | Reserved app display name |
   | `STORE_PRODUCT_ID` | 12-character Store ID used for manual checks and updates |

3. Open **Actions > Microsoft Store > Run workflow** on `main`. Enter the
   published release tag, for example `v1.0.0`. Leave both boxes unchecked.
   The workflow checks both ZIP hashes, executable architectures
   and versions, then builds one bundle. `v1.0.0` becomes MSIX `1.0.0.0`;
   the fourth component is reserved for the Store.
4. Download the **store-bundle** artifact and extract the `.msixbundle`.
   Review the package on test devices and run the Windows App Certification
   Kit. For local installation use a separately signed test copy. Upload the
   original bundle to Partner Center, not the ZIP or the test-signed copy.
   Microsoft signs the Store distribution.
5. Complete the listing, including real screenshots, a publicly accessible
   privacy policy URL, age ratings, availability and pricing. Explain why
   the native desktop application needs `runFullTrust` and describe the
   Windows APIs it uses. Review and submit the first listing in Partner Center.

See the [MSIX readiness checklist](https://learn.microsoft.com/windows/apps/publish/store-readiness-checklist).
The private repository README is not a public privacy policy URL.

## Later updates

GitHub releases, pushes and merges never submit to Microsoft. Run **Microsoft
Store** manually for the **store-bundle** artifact. Leave the commit field
empty for packaging and access checks. **Packaging alone never submits.** For updates
to a live, free listing, the submission job uses GitHub OIDC and the
[Microsoft Store submission API](https://learn.microsoft.com/windows/uwp/monetize/manage-app-submissions).
It needs neither a client secret nor a GitHub deployment environment.

1. In the tenant associated with Partner Center, register a single-tenant
   Entra application for this repository. Add a [federated credential](https://learn.microsoft.com/entra/workload-id/workload-identity-federation-create-trust)
   with issuer `https://token.actions.githubusercontent.com`, audience
   `api://AzureADTokenExchange` and the exact subject printed by this command
   from the repository (including immutable IDs). Do not trust pull requests
   or other branches.

   ```powershell
   $prefix = gh api 'repos/{owner}/{repo}/actions/oidc/customization/sub' --jq .sub_claim_prefix
   if (!$prefix) { throw 'Check the repository OIDC subject configuration.' }
   "${prefix}:ref:refs/heads/main"
   ```

2. In Partner Center **Account settings > User management**, associate the
   application with this product. Start with [product-level permissions](https://learn.microsoft.com/windows/apps/publish/partner-center/assign-product-level-custom-permissions-to-account-users)
   for Packages, New submission creation and Store submission. Microsoft's
   [API setup guide](https://learn.microsoft.com/windows/uwp/monetize/create-and-manage-submissions-using-windows-store-services)
   specifies the account-wide Manager role. If scoped access is insufficient,
   leave automation off pending an account owner's review.
3. Set repository variables `AZURE_AD_TENANT_ID` and
   `AZURE_AD_APPLICATION_CLIENT_ID`. Run **Microsoft Store** on `main` with
   the latest stable tag and only **Check Partner Center access** selected.
   This verifies read access and package identity, not write permissions.
4. Once the listing is live, have someone other than the author with write
   access approve the final PR revision before merging it into `main`. Wait
   for **Windows CI and release** to succeed. Review the latest stable release.
   Its tag must point to the exact merge commit still at the tip of `main`.
   Direct pushes, older tags and reruns cannot authorize a submission.
5. Only **@atulmgupta** can approve a submission. If the legacy workflow
   was disabled, enable **Microsoft Store** only after these checks are on
   `main`. Start a **new** Microsoft
   Store run on `main`, enter the release tag and the full 40-character
   commit ID, select **Approve submitting** and leave **Check Partner Center
   access** off. A new approval is required for every submission attempt.

The job updates the single MSIX bundle in a copy of the published listing.
It skips equal or older versions and never deletes or takes over a pending
submission. If a draft or certification blocks an update, resolve it first
and start a new **Microsoft Store** run with the latest release. Microsoft still
certifies each submission before publishing it.

## Versioning

The first version comes from `Cargo.toml`. Subsequent releases use the most
recent stable version tag on the branch. A breaking commit (`feat!:` or a
`BREAKING CHANGE:` footer) increments the major version, `feat:` increments
the minor version and other changes increment the patch. A higher Cargo
version can set the next release explicitly. If that version is already taken
or older than a stable tag on another branch, the next patch above the highest
stable tag is used. Rerunning a published commit does not replace its assets.
